//! `osab solve`: reads a model, runs it through the engine (the mesh step, then the solver) and writes the
//! results.
//!
//! Where the results go depends on the name given with `-o`:
//! - `<name>.results`: a results folder (`osab_engine::store`), written case by case. The kinds of results
//!   not worked out at the run are worked out later, when asked, by `osab results`.
//! - any other name: one compact JSON file of the whole results. Each case is written to a side file
//!   (`<name>.cases.part`) as soon as it is known, and the two are joined at the end, so a model with many
//!   load cases needs the memory of a few.
//! - no `-o`: nothing is written; only the summary is printed.
//!
//! The summary is one line per case: its largest translation and its equilibrium check.

use std::io::Write;
use std::path::{Path, PathBuf};

use osab_solver::{Model, Results, RunOptions, Setting};

#[cfg(feature = "mem-profile")]
use crate::mem;
use crate::{memory, order, threads, USAGE};

/// The parts of a case's results `--only` can keep.
const PARTS: [&str; 7] = [
    "displacements",
    "reactions",
    "frames",
    "links",
    "shells",
    "stories",
    "piers",
];

/// What the command line asks `osab solve` for, besides the run options.
struct SolveArgs {
    /// The model file.
    input: PathBuf,
    /// `-o`: a results folder (`.results`) or a results file; none: the summary only.
    output: Option<PathBuf>,
    /// `--timing`: print the time of each phase at the end.
    timing: bool,
    /// `--only`: the parts of each case to keep (names from [`PARTS`]); none: every part.
    only: Option<Vec<String>>,
}

/// Runs `osab solve` (see the module notes): reads the arguments and the model, runs it, prints the
/// summary and writes the results.
pub(super) fn solve(args: &[String], mut options: RunOptions) -> Result<(), String> {
    let SolveArgs {
        input,
        output,
        timing,
        only,
    } = parse_args(args, &mut options)?;
    // A results folder: primary results, and the kinds --only names, at the run.
    let folder = output
        .clone()
        .filter(|o| o.extension().is_some_and(|e| e == "results"));
    set_results_options(
        &mut options,
        output.as_deref(),
        folder.is_some(),
        only.as_deref(),
    );
    if timing {
        osab_solver::timing::record();
    }
    let mut clock = osab_solver::timing::Clock::new();
    let text = std::fs::read_to_string(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let model: Model = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    clock.lap("read model");

    // Each case is summed up and written as soon as it is known (into a file of the cases, put together
    // with the rest at the end), so many load cases need the memory of a few.
    let mut lines: Vec<String> = Vec::new();
    let mut folder_writer = match &folder {
        Some(dir) => Some(osab_engine::store::RunWriter::create(dir, &model)?),
        None => None,
    };
    // The side file of the cases: its path, its writer and the number of cases written to it.
    let mut cases_file = match output.as_ref().filter(|_| folder.is_none()) {
        Some(out) => {
            let path = with_suffix(out, ".cases.part");
            let file =
                std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Some((path, std::io::BufWriter::new(file), 0usize))
        }
        None => None,
    };
    let run = osab_engine::run_each_with(
        &osab_mesh::StandardMesher,
        &model,
        None,
        &options,
        &mut |mut case| {
            let filter_time = osab_solver::timing::Span::new("results: filtering and summary");
            lines.push(summary_line(&case));
            if let Some(writer) = &mut folder_writer {
                let _write_time = osab_solver::timing::Span::new("writing: results folder");
                return writer.case(&case).map_err(osab_solver::Error::Invalid);
            }
            let Some((_, writer, written)) = &mut cases_file else {
                return Ok(());
            };
            if let Some(keep) = &only {
                keep_only(&mut case, keep);
            }
            drop(filter_time);
            let _write_time = osab_solver::timing::Span::new("writing: case serialization");
            // Compact, as an element of the results' `cases`.
            (|| -> std::io::Result<()> {
                if *written > 0 {
                    writer.write_all(b",")?;
                }
                serde_json::to_writer(&mut *writer, &case)?;
                Ok(())
            })()
            .map_err(|e| osab_solver::Error::Invalid(format!("results file: {e}")))?;
            *written += 1;
            Ok(())
        },
    );
    // A run that stops removes the side file and says how far it got.
    let results = run.map_err(|e| {
        if let Some((path, _, _)) = &cases_file {
            let _ = std::fs::remove_file(path);
        }
        if timing {
            eprint!(
                "time per phase until it stopped:\n{}",
                osab_solver::timing::report(&osab_solver::timing::take())
            );
        }
        let hint = if matches!(e, osab_solver::Error::TooBigForMemory { .. }) {
            " (--force runs it anyway; --memory GB gives the free memory to plan with)"
        } else {
            ""
        };
        format!("{e}{hint}")
    })?;
    clock.lap("run (total)");

    print_summary(&input, &model, &results.notes, &lines);
    clock.lap("summary");
    if let (Some(dir), Some(writer)) = (&folder, folder_writer) {
        writer.finish(&model, results)?;
        clock.lap("write results folder");
        let size: u64 = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .map(|metadata| metadata.len())
            .sum();
        println!(
            "results written to {} ({:.1} MB)",
            dir.display(),
            size as f64 * 1e-6
        );
    } else if let (Some(out), Some((cases_path, cases_writer, written))) = (output, cases_file) {
        let size = join_results_file(&out, &results, &cases_path, cases_writer, written)?;
        clock.lap("write results file");
        println!(
            "results written to {} ({:.1} MB)",
            out.display(),
            size as f64 * 1e-6
        );
    }
    if timing {
        print!(
            "time per phase:\n{}",
            osab_solver::timing::report(&osab_solver::timing::take())
        );
        #[cfg(feature = "mem-profile")]
        println!(
            "most memory in use at any time: {:.2} GB",
            mem::highest() as f64 / (1024.0 * 1024.0 * 1024.0)
        );
    }
    Ok(())
}

/// Reads the arguments of `osab solve`. The ones that steer the run (threads, order, memory, side by side)
/// go straight into `options`; the rest come back.
fn parse_args(args: &[String], options: &mut RunOptions) -> Result<SolveArgs, String> {
    let mut input = None;
    let mut output = None;
    let mut timing = false;
    let mut only: Option<Vec<String>> = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" => output = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--timing" => timing = true,
            "--threads" => options.resources.threads = Setting::Value(threads(args.next())?),
            "--order" => options.resources.order = Setting::Value(order(args.next())?),
            // The free memory to plan with, in GB, instead of what the system reports.
            "--memory" => options.resources.available = Setting::Value(Some(memory(args.next())?)),
            // Go on even when the estimate says the analysis will not fit in memory.
            "--force" => options.memory.force = Setting::Value(true),
            // Cracked cases solved at once (0: as many as the memory allows); results do not depend on it.
            "--side-by-side" => {
                let count: usize = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--side-by-side needs a number of cases (0: as the memory allows)")?;
                options.cracked_side_by_side = Setting::Value(count);
            }
            "--only" => {
                let list: Vec<String> = args
                    .next()
                    .ok_or(USAGE)?
                    .split(',')
                    .map(str::to_string)
                    .collect();
                if let Some(bad) = list.iter().find(|p| !PARTS.contains(&p.as_str())) {
                    return Err(format!(
                        "--only: unknown part {bad} (parts: {})",
                        PARTS.join(", ")
                    ));
                }
                only = Some(list);
            }
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let input = input.ok_or(USAGE)?;
    Ok(SolveArgs {
        input,
        output,
        timing,
        only,
    })
}

/// Sets which kinds of results the run works out and where the parts that do not fit in memory go.
/// `to_folder`: the results go to a results folder.
fn set_results_options(
    options: &mut RunOptions,
    output: Option<&Path>,
    to_folder: bool,
    only: Option<&[String]>,
) {
    // Into a results folder without --only: primary results only; the other kinds are worked out when
    // asked (`osab results`).
    if to_folder && only.is_none() {
        options.at_run = Setting::Value(Vec::new());
    }
    // Only the kinds of results asked for are worked out (displacements, reactions and links always are).
    if let Some(keep) = only {
        use osab_solver::later::Kind;
        let kinds: Vec<Kind> = [
            ("frames", Kind::Frames),
            ("shells", Kind::Shells),
            ("stories", Kind::Stories),
            ("piers", Kind::Piers),
        ]
        .into_iter()
        .filter(|(part, _)| keep.iter().any(|k| k == part))
        .map(|(_, kind)| kind)
        .collect();
        options.at_run = Setting::Value(kinds);
    }
    // The combinations' parts that do not fit in memory go next to the results (usually the larger
    // disk), else to the system's temporary folder.
    if let Some(out) = output {
        let dir = out.parent().filter(|d| !d.as_os_str().is_empty());
        options.memory.spill_dir =
            Setting::Value(Some(dir.map_or_else(|| ".".into(), PathBuf::from)));
    }
}

/// Clears the parts of a case's results that `--only` does not name. `stories` covers the joint and story
/// drifts, the story forces and the diaphragm values; `piers` the pier and spandrel forces.
fn keep_only(case: &mut osab_solver::results::CaseResults, only: &[String]) {
    let keep = |part: &str| only.iter().any(|k| k == part);
    if !keep("displacements") {
        case.displacements.clear();
    }
    if !keep("reactions") {
        case.reactions.clear();
    }
    if !keep("frames") {
        case.frames.clear();
    }
    if !keep("links") {
        case.links.clear();
    }
    if !keep("shells") {
        case.shells.clear();
    }
    if !keep("stories") {
        case.joint_drifts.clear();
        case.story_drifts.clear();
        case.story_forces.clear();
        case.diaphragm_cm.clear();
        case.diaphragm_accelerations.clear();
    }
    if !keep("piers") {
        case.pier_forces.clear();
        case.spandrel_forces.clear();
    }
}

/// Prints the run's summary: the model (its title, else its file name) and its size, the run's notes,
/// then one line per case.
fn print_summary(input: &Path, model: &Model, notes: &[String], lines: &[String]) {
    println!(
        "{}: {} nodes, {} frames, {} load cases (units {}, {})",
        if model.title.is_empty() {
            input.display().to_string()
        } else {
            model.title.clone()
        },
        model.nodes.len(),
        model.frames.len(),
        model.load_cases.len(),
        model.units.force,
        model.units.length
    );
    for note in notes {
        println!("note: {note}");
    }
    for line in lines {
        println!("{line}");
    }
}

/// Writes the results file `out`: the run's results with an empty `cases`, then the side file's cases
/// (`written` of them, comma-separated) put in its place. Removes the side file after the write attempt
/// and returns the size of `out` in bytes on success.
fn join_results_file(
    out: &Path,
    results: &Results,
    cases_path: &Path,
    cases_writer: std::io::BufWriter<std::fs::File>,
    written: usize,
) -> Result<u64, String> {
    let head = serde_json::to_string(results).expect("results serialize");
    let key = ",\"cases\":";
    // Just after `"cases":`, before its `[]`.
    let at = head.find(&format!("{key}[]")).expect("results have cases") + key.len();
    let size = (|| -> std::io::Result<u64> {
        cases_writer.into_inner().map_err(|e| e.into_error())?;
        let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
        file.write_all(&head.as_bytes()[..at])?;
        file.write_all(b"[")?;
        if written > 0 {
            std::io::copy(&mut std::fs::File::open(cases_path)?, &mut file)?;
        }
        file.write_all(b"]")?;
        file.write_all(&head.as_bytes()[at + 2..])?;
        file.flush()?;
        Ok(std::fs::metadata(out)?.len())
    })();
    let _ = std::fs::remove_file(cases_path);
    size.map_err(|e| format!("{}: {e}", out.display()))
}

/// `path` with `suffix` added to its file name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// One line of the run's summary: a case's largest translation and its equilibrium check.
fn summary_line(case: &osab_solver::results::CaseResults) -> String {
    let largest = case
        .displacements
        .iter()
        .flat_map(|joint| {
            (0..3)
                .map(move |direction| (&joint.node, direction, joint.values.as_array()[direction]))
        })
        .max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()));
    let movement = match largest {
        Some((node, direction, value)) => format!(
            "max translation {value:.6e} ({}) at node {node}",
            ["ux", "uy", "uz"][direction]
        ),
        None => "no nodes".to_string(),
    };
    let name = match case.step {
        Some(step) => format!("{} ({step:?})", case.id),
        None => case.id.to_string(),
    };
    match &case.equilibrium {
        Some(check) => {
            let ok = if check.is_ok() { "ok" } else { "CHECK" };
            // Internal forces so many times the loads that the round-off forgiven could hide a lost
            // millionth of the load: said on its own.
            let amplified = if check.amplified() {
                format!(
                    "; internal forces {:.1e} times the loads (round-off forgiven in proportion)",
                    check.amplification
                )
            } else {
                String::new()
            };
            format!(
                "  case {name}: {movement}; equilibrium {ok} (error {:.1e}, residual {:.1e}); beyond round-off {:.1e}{amplified}",
                check.relative_error,
                check.residual,
                if check.error_beyond_roundoff.is_nan() || check.residual_beyond_roundoff.is_nan() {
                    f64::NAN
                } else {
                    check.error_beyond_roundoff.max(check.residual_beyond_roundoff)
                }
            )
        }
        None if case.spectrum => {
            let base = case.base_reaction.unwrap_or_default();
            format!(
                "  spectrum case {name}: {movement}; base reactions FX {:.6e}, FY {:.6e}",
                base[0], base[1]
            )
        }
        None => format!("  combination {name}: {movement}"),
    }
}
