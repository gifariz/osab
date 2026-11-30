//! OSAB developer CLI.
//!
//!   osab solve <model.osab> [-o results.json] [--only parts] [--timing] [--threads N] [--memory GB] [--force]
//!                                                mesh and solve a model, print a summary, write results
//!                                                (compact JSON) case by case (--only: the parts of each case to write,
//!                                                of displacements, reactions, frames, links, shells, stories,
//!                                                piers (pier and spandrel forces),
//!                                                comma-separated; frames, shells, stories and piers
//!                                                not named are not worked out at all; --timing: the time of each phase;
//!                                                --threads: threads for the solver, 0 = one per core
//!                                                (the default); --side-by-side N: cracked cases solved
//!                                                at once, 0 = as many as the memory allows (the default),
//!                                                1 = one at a time)
//!   osab solve <model.osab> -o <name>.results [--only parts] ...
//!                                                the same, into a results folder (format 8): primary
//!                                                results (and the kinds --only names) at the run, the
//!                                                rest worked out when asked (`osab results`)
//!   osab results <name>.results list             the cases and the kinds stored
//!   osab results <name>.results get --case ID [--step max|min|N] --kind K [-o file]
//!                                                a kind of a case as JSON (primary, frames, shells,
//!                                                stories, piers): stored, or worked out and stored
//!   osab results <name>.results make --kind K [--cases all|A,B]
//!                                                work out and store a kind, no output (all, the
//!                                                default: every case)
//!   osab results <name>.results delete-derived   delete the stored kinds but primary
//!   osab mesh <model.osab> [-o analysis.json] [--timing]
//!                                                the mesh step only: print a summary, write the
//!                                                analysis model (joints, elements, frame pieces)
//!   osab bench [benchmarks-dir] [--threads N]   compare all benchmarks with their reference results
//!   osab api <analyze|orient|mesh>              JSON model on stdin -> {"ok": ...} or {"error": ...}
//!                                                on stdout (the same replies as the app's solver)
//!   osab import <model.e2k|.$et|.f2k|.$sf> [-o model.osab] [--report r.json] [--names n.json] [--strict] [--crack-setup] [--extra x.json] [--force]
//!                                                an analysis text model into an OSAB model (with
//!                                                --extra, what checks/convert_extra.py read from the
//!                                                model the text came from: generated lateral loads, code spectra,
//!                                                section properties); prints
//!                                                the report (unknown and not converted first). Exit 0;
//!                                                2: not readable (not a text model, another program,
//!                                                unknown units) or --strict with unknowns; 3: --strict
//!                                                with items not converted
//!   osab export <model.osab> --to e2k|f2k [-o out] [--stories S1,S2] [--strict]
//!                                                an OSAB model as a text model; prints what was not
//!                                                written (exit 3 with --strict when anything was not)

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use osab_solver::{api, bench, Model};

const USAGE: &str = "usage:\n  osab solve <model.osab> [-o results.json | -o name.results] [--only parts] [--timing] [--threads N] [--memory GB] [--force] [--order md|nd|auto] [--side-by-side N]\n  osab results <name.results> list | get --case ID [--step max|min|N] --kind K [-o file] | make --kind K [--cases all|A,B] | delete-derived\n  osab mesh <model.osab> [-o analysis.json] [--timing] [--estimate [--threads N] [--memory GB] [--order md|nd|auto]]\n  osab bench [benchmarks-dir] [--threads N] [--order md|nd|auto]\n  osab import <model.e2k|.$et|.f2k|.$sf> [-o model.osab] [--report r.json] [--names n.json] [--strict] [--crack-setup]\n  osab export <model.osab> --to e2k|f2k [-o out] [--stories S1,S2] [--strict]";

/// Reads the value of `--memory` (GB, `12` or `12G`) and gives the solver that free memory to plan with.
fn memory(value: Option<&String>) -> Result<(), String> {
    let gb = value
        .and_then(|v| v.trim_end_matches(['G', 'g']).parse::<f64>().ok())
        .filter(|v| *v > 0.0)
        .ok_or(USAGE)?;
    osab_solver::memory::set_available(Some((gb * 1024.0 * 1024.0 * 1024.0) as u64));
    Ok(())
}

/// Reads the value of `--order` (`md`: minimum degree; `nd`: nested dissection; `auto`, the default:
/// both, the one with less work).
fn order(value: Option<&String>) -> Result<(), String> {
    use osab_solver::order::{set_method, Method};
    match value.map(String::as_str) {
        Some("md") => set_method(Method::MinimumDegree),
        Some("nd") => set_method(Method::NestedDissection),
        Some("auto") => set_method(Method::Smaller),
        _ => return Err(USAGE.to_string()),
    }
    Ok(())
}

/// Reads the value of `--threads` and sets the solver's threads.
fn threads(value: Option<&String>) -> Result<(), String> {
    let n = value.and_then(|v| v.parse::<usize>().ok()).ok_or(USAGE)?;
    osab_solver::parallel::set_threads(n);
    Ok(())
}

#[cfg(feature = "mem-profile")]
mod mem;

#[cfg(feature = "mem-profile")]
#[global_allocator]
static COUNTING: mem::Counting = mem::Counting;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "mem-profile")]
    let _ = osab_solver::timing::MEMORY.set(mem::probe);
    // One thread per core unless --threads says otherwise (the results do not depend on it).
    osab_solver::parallel::set_threads(0);
    let result = match args.first().map(String::as_str) {
        Some("import") => return convert_import(&args[1..]),
        Some("export") => return convert_export(&args[1..]),
        Some("solve") => solve(&args[1..]),
        Some("mesh") => mesh(&args[1..]),
        Some("bench") => run_bench(&args[1..]),
        Some("results") => results(&args[1..]),
        Some("api") => run_api(&args[1..]),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}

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

/// `osab results <folder> list | get | make | delete-derived`.
fn results(args: &[String]) -> Result<(), String> {
    use osab_mesh::folder::{self, kind_name, kind_named, Stored};
    let (dir, what) = match args {
        [dir, what, ..] => (PathBuf::from(dir), what.as_str()),
        _ => return Err(USAGE.to_string()),
    };
    let mut stored = Stored::open(&dir)?;
    let mut case = None;
    let mut step: Option<String> = None;
    let mut kind = None;
    let mut cases: Option<String> = None;
    let mut output = None;
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--case" => case = Some(it.next().ok_or(USAGE)?.clone()),
            "--step" => step = Some(it.next().ok_or(USAGE)?.clone()),
            "--kind" => {
                let k = it.next().ok_or(USAGE)?;
                kind = Some(kind_named(k).ok_or_else(|| {
                    format!("--kind: unknown kind {k} (primary, frames, shells, stories, piers)")
                })?);
            }
            "--cases" => cases = Some(it.next().ok_or(USAGE)?.clone()),
            "-o" => output = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let number = |stored: &Stored, id: &str| {
        stored
            .case_number(id)
            .ok_or_else(|| format!("{}: no case {id}", dir.display()))
    };
    match what {
        "list" => {
            println!(
                "{}: {} cases, {} joints, {} modes",
                dir.display(),
                stored.cases().len(),
                stored.joints(),
                stored.modes()
            );
            for k in osab_solver::later::Kind::ALL {
                let n = (0..stored.cases().len())
                    .filter(|&c| stored.stored(c, k))
                    .count();
                println!(
                    "  {:8} stored for {n} case(s), {:.1} MB",
                    kind_name(k),
                    stored.size(k) as f64 * 1e-6
                );
            }
            for (i, c) in stored.cases().iter().enumerate() {
                let kinds: Vec<&str> = osab_solver::later::Kind::ALL
                    .into_iter()
                    .filter(|k| stored.stored(i, *k))
                    .map(kind_name)
                    .collect();
                println!("  {}: {}", c.name(), kinds.join(", "));
            }
        }
        "get" => {
            let id = case.ok_or("get: --case is needed")?;
            let k = kind.ok_or("get: --kind is needed")?;
            let i = stored
                .entry(&id, step.as_deref())
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            let mut v = folder::get(&mut stored, i, k)?;
            v["id"] = serde_json::json!(id);
            if let Some(s) = &stored.cases()[i].step {
                v["step"] = s.clone();
            }
            let text = serde_json::to_string(&v).expect("json");
            match output {
                Some(path) => {
                    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?
                }
                None => println!("{text}"),
            }
        }
        "make" => {
            let k = kind.ok_or("make: --kind is needed")?;
            let made = match cases.as_deref() {
                // Every case, combinations with a maximum and a minimum and spectrum cases too.
                None | Some("all") => folder::make_all(&mut stored, k)?,
                Some(ids) => {
                    let list: Vec<usize> = ids
                        .split(',')
                        .map(|id| number(&stored, id))
                        .collect::<Result<_, _>>()?;
                    folder::make(&mut stored, &list, k)?
                }
            };
            println!("{}: {made} case(s) worked out and stored", kind_name(k));
        }
        "delete-derived" => {
            stored.delete_derived()?;
            println!("{}: stored kinds but primary deleted", dir.display());
        }
        _ => return Err(USAGE.to_string()),
    }
    Ok(())
}

fn solve(args: &[String]) -> Result<(), String> {
    let mut input = None;
    let mut output = None;
    let mut timing = false;
    let mut only: Option<Vec<String>> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => output = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--timing" => timing = true,
            "--threads" => threads(it.next())?,
            "--order" => order(it.next())?,
            // The free memory to plan with, in GB, instead of what the system reports.
            "--memory" => memory(it.next())?,
            // Go on even when the estimate says the analysis will not fit in memory.
            "--force" => osab_solver::memory::set_force(true),
            // Cracked cases solved at once (0: as many as the memory allows); results do not depend on it.
            "--side-by-side" => {
                let n: usize = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or("--side-by-side needs a number of cases (0: as the memory allows)")?;
                osab_solver::cracked::set_side_by_side((n > 0).then_some(n));
            }
            "--only" => {
                let list: Vec<String> = it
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
            _ if input.is_none() => input = Some(PathBuf::from(a)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let input = input.ok_or(USAGE)?;
    // A results folder: primary results, and the kinds --only names, at the run.
    let folder = output
        .clone()
        .filter(|o| o.extension().is_some_and(|e| e == "results"));
    if folder.is_some() && only.is_none() {
        osab_solver::later::set_at_run(&[]);
    }
    // Only the kinds of results asked for are worked out (displacements, reactions and links always are).
    if let Some(keep) = &only {
        use osab_solver::later::Kind;
        let kinds: Vec<Kind> = [
            ("frames", Kind::Frames),
            ("shells", Kind::Shells),
            ("stories", Kind::Stories),
            ("piers", Kind::Piers),
        ]
        .into_iter()
        .filter(|(p, _)| keep.iter().any(|k| k == p))
        .map(|(_, k)| k)
        .collect();
        osab_solver::later::set_at_run(&kinds);
    }
    // The combinations' parts that do not fit in memory go next to the results (usually the larger
    // disk), else to the system's temporary folder.
    if let Some(out) = &output {
        let dir = out.parent().filter(|d| !d.as_os_str().is_empty());
        osab_solver::memory::set_spill_dir(Some(dir.map_or_else(|| ".".into(), PathBuf::from)));
    }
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
    let mut writer = match &folder {
        Some(dir) => Some(osab_mesh::folder::RunWriter::create(dir, &model)?),
        None => None,
    };
    let mut cases_file = match output.as_ref().filter(|_| folder.is_none()) {
        Some(out) => {
            let path = with_suffix(out, ".cases.part");
            let f = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Some((path, std::io::BufWriter::new(f), 0usize))
        }
        None => None,
    };
    let run = osab_mesh::run_each(&model, None, &mut |mut case| {
        let filter_time = osab_solver::timing::Span::new("results: filtering and summary");
        lines.push(summary_line(&case));
        if let Some(wr) = &mut writer {
            let _write_time = osab_solver::timing::Span::new("writing: results folder");
            return wr.case(&case).map_err(osab_solver::Error::Invalid);
        }
        let Some((_, w, n)) = &mut cases_file else {
            return Ok(());
        };
        if let Some(keep) = &only {
            let keep = |p: &str| keep.iter().any(|k| k == p);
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
        drop(filter_time);
        let _write_time = osab_solver::timing::Span::new("writing: case serialization");
        // Compact, as an element of the results' `cases`.
        (|| -> std::io::Result<()> {
            if *n > 0 {
                w.write_all(b",")?;
            }
            serde_json::to_writer(&mut *w, &case)?;
            Ok(())
        })()
        .map_err(|e| osab_solver::Error::Invalid(format!("results file: {e}")))?;
        *n += 1;
        Ok(())
    });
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
    for note in &results.notes {
        println!("note: {note}");
    }
    for line in &lines {
        println!("{line}");
    }
    clock.lap("summary");
    if let (Some(dir), Some(wr)) = (&folder, writer) {
        wr.finish(&model, results)?;
        clock.lap("write results folder");
        let size: u64 = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok()?.metadata().ok())
            .map(|m| m.len())
            .sum();
        println!(
            "results written to {} ({:.1} MB)",
            dir.display(),
            size as f64 * 1e-6
        );
    } else if let (Some(out), Some((path, w, n))) = (output, cases_file) {
        // The rest of the results with an empty `cases`, then the cases written so far in its place.
        let head = serde_json::to_string(&results).expect("results serialize");
        let key = ",\"cases\":";
        let at = head.find(&format!("{key}[]")).expect("results have cases") + key.len();
        let size = (|| -> std::io::Result<u64> {
            w.into_inner().map_err(|e| e.into_error())?;
            let mut f = std::io::BufWriter::new(std::fs::File::create(&out)?);
            f.write_all(&head.as_bytes()[..at])?;
            f.write_all(b"[")?;
            if n > 0 {
                std::io::copy(&mut std::fs::File::open(&path)?, &mut f)?;
            }
            f.write_all(b"]")?;
            f.write_all(&head.as_bytes()[at + 2..])?;
            f.flush()?;
            Ok(std::fs::metadata(&out)?.len())
        })()
        .map_err(|e| format!("{}: {e}", out.display()))?;
        let _ = std::fs::remove_file(&path);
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
        .flat_map(|n| (0..3).map(move |d| (&n.node, d, n.values.as_array()[d])))
        .max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()));
    let movement = match largest {
        Some((node, d, v)) => format!(
            "max translation {v:.6e} ({}) at node {node}",
            ["ux", "uy", "uz"][d]
        ),
        None => "no nodes".to_string(),
    };
    let name = match case.step {
        Some(step) => format!("{} ({step:?})", case.id),
        None => case.id.to_string(),
    };
    match &case.equilibrium {
        Some(eq) => {
            let ok = if eq.is_ok() { "ok" } else { "CHECK" };
            format!(
                "  case {name}: {movement}; equilibrium {ok} (error {:.1e}, residual {:.1e})",
                eq.relative_error, eq.residual
            )
        }
        None if case.spectrum => {
            let b = case.base_reaction.unwrap_or_default();
            format!(
                "  spectrum case {name}: {movement}; base reactions FX {:.6e}, FY {:.6e}",
                b[0], b[1]
            )
        }
        None => format!("  combination {name}: {movement}"),
    }
}

fn mesh(args: &[String]) -> Result<(), String> {
    let mut input = None;
    let mut output = None;
    let mut timing = false;
    let mut estimate = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => output = Some(PathBuf::from(it.next().ok_or(USAGE)?)),
            "--timing" => timing = true,
            // The memory the analysis will need and how it will be run, without running it.
            "--estimate" => estimate = true,
            "--threads" => threads(it.next())?,
            "--order" => order(it.next())?,
            "--memory" => memory(it.next())?,
            _ if input.is_none() => input = Some(PathBuf::from(a)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let input = input.ok_or(USAGE)?;
    let text = std::fs::read_to_string(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let model: Model = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if timing {
        osab_solver::timing::record();
    }
    let mesh_and_report = || {
        let m = osab_mesh::mesh(&model);
        if timing {
            print!(
                "time per phase:
{}",
                osab_solver::timing::report(&osab_solver::timing::take())
            );
        }
        m
    };
    let m = mesh_and_report().map_err(|e| e.to_string())?;
    println!(
        "{}: {} joints ({} made by the mesh step), {} shell elements, {} frame elements, {} edge constraints",
        input.display(),
        m.model.nodes.len(),
        m.info.joints.len(),
        m.model.areas.len(),
        m.model.frames.len(),
        m.model.edge_constraints.len()
    );
    for note in &m.notes {
        println!("note: {note}");
    }
    if let Some(out) = output {
        let json = api::model_to_json(&m.model);
        std::fs::write(
            &out,
            json + "
",
        )
        .map_err(|e| format!("{}: {e}", out.display()))?;
        println!("analysis model written to {}", out.display());
    }
    if estimate {
        if timing {
            osab_solver::timing::record();
        }
        let e = osab_solver::estimate(&m.model).map_err(|e| {
            let hint = if matches!(e, osab_solver::Error::TooBigForMemory { .. }) {
                " (--memory GB gives the free memory to plan with)"
            } else {
                ""
            };
            format!("{e}{hint}")
        })?;
        if timing {
            print!(
                "time per phase of the estimate:
{}",
                osab_solver::timing::report(&osab_solver::timing::take())
            );
        }
        println!("{} equations", e.equations);
        println!("{}", e.describe().trim_start());
        if let Some(note) = e.note() {
            println!("note: {note}");
        }
    }
    Ok(())
}

fn run_bench(args: &[String]) -> Result<(), String> {
    let mut root = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--threads" => threads(it.next())?,
            "--order" => order(it.next())?,
            _ if root.is_none() => root = Some(PathBuf::from(a)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let root = root.unwrap_or_else(|| Path::new("tests/benchmarks").to_path_buf());
    let run = |m: &Model| osab_mesh::run(m).map_err(|e| e.to_string());
    let checks = bench::run_all(&root, &run)?;
    print!("{}", bench::report(&checks));
    if checks.iter().all(|c| c.pass) {
        println!("\nall {} values within tolerance", checks.len());
        Ok(())
    } else {
        Err("some benchmark values are outside tolerance".into())
    }
}

/// Prints {"ok": value} or {"error": report}; both count as a successful run.
fn run_api(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or_default();
    if !osab_mesh::api::COMMANDS.contains(&command) {
        return Err(USAGE.to_string());
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    println!("{}", osab_mesh::api::call(command, &text, None));
    Ok(())
}

/// Prints the usage and gives the exit code of a usage error.
fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::FAILURE
}

/// `osab import <text model> [-o model.osab] [--report r.json] [--names n.json] [--strict] [--extra x.json]
/// [--force]`. Without `-o` the model goes next to the text (`<name>.osab`); an existing file there is kept
/// unless `--force`.
fn convert_import(args: &[String]) -> ExitCode {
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

/// `osab export <model.osab> --to e2k|f2k [-o out] [--stories S1,S2] [--strict]`.
fn convert_export(args: &[String]) -> ExitCode {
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
            // Read as `solve` and `mesh` read it: not checked as an analysis model, since openings, areas of
            // more corners and sections given by their shape are the mesh step's to work out.
            serde_json::from_str::<Model>(&t).map_err(|e| e.to_string())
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
