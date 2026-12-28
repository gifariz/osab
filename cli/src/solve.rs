//! `osab solve`: reads a model, runs it through the engine (the mesh step, then the solver) and writes the
//! results.
//!
//! Where the results go depends on the name given with `-o`:
//! - `<name>.results`: a results folder (`osab_engine::store`), written case by case. The kinds of results
//!   not worked out at the run are worked out later, when asked, by `osab results`.
//! - any other name: one compact JSON file of the whole results. Each case is written to a side file
//!   (`<name>.cases.part`) as soon as it is known, and the two are joined at the end, so a model with many
//!   load cases needs the memory of a few. Joining them copies the cases once; a results folder needs no
//!   such copy (quicker for a large model).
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
    /// `--add`: add to the results folder of an earlier run (only the changed cases run).
    add: bool,
    /// `--log`: where the run log goes (the file given, else `<model>.log` beside the model); none: no log.
    log: Option<PathBuf>,
}

/// Runs `osab solve` (see the module notes): reads the arguments and the model, runs it, prints the
/// summary and writes the results.
pub(super) fn solve(args: &[String], mut options: RunOptions) -> Result<(), String> {
    let SolveArgs {
        input,
        output,
        timing,
        only,
        add,
        log,
    } = parse_args(args, &mut options)?;
    if let Some(path) = &log {
        options.log = run_log(path, &input)?;
    }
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
    // A case is written and freed on a thread of its own while the next is made: the memory plan counts it.
    if options.resources.threads() > 1 {
        options.memory.results_held = Setting::Value(1);
    }
    if timing {
        osab_solver::timing::record();
    }
    let mut clock = osab_solver::timing::Clock::new();
    let (model, record_notes) = osab_engine::records::read_model(&input)?;
    for n in &record_notes {
        println!("note: {n}");
    }
    clock.lap("read model");
    if let (true, Some(dir)) = (add, &folder) {
        let mut lines = Vec::new();
        let added = osab_engine::store::add_run(
            &osab_mesh::StandardMesher,
            dir,
            &model,
            &options,
            &mut |c| {
                lines.push(summary_line(c));
                Ok(())
            },
        )?;
        if let Some(added) = added {
            for l in &lines {
                println!("{l}");
            }
            println!(
                "added to {}: {} case(s) kept, run again: {}",
                dir.display(),
                added.kept,
                if added.run.is_empty() {
                    "none".to_string()
                } else {
                    added.run.join(", ")
                }
            );
            return Ok(());
        }
        println!(
            "{}: no earlier results of this structure to add to: a full run",
            dir.display()
        );
    }

    // Each case is summed up and written as soon as it is known (into a file of the cases, put together
    // with the rest at the end), so many load cases need the memory of a few.
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let folder_sink = match &folder {
        Some(dir) => {
            let sink = osab_engine::store::FolderSink::waiting(dir, &model, options.resume)?;
            let sink_lines = lines.clone();
            let sink = std::sync::Arc::new(
                sink.with_options(&options)
                    .with_restart_notice(|line| println!("{line}"))
                    .with_on_bounds(move |max| {
                        if let Some(osab_solver::results::Saved::Bounds { count }) = max.saved {
                            sink_lines
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(format!("  history case {}: {count} sample(s)", max.id));
                        }
                    }),
            );
            options.history_sink = Some(sink.clone());
            Some(sink)
        }
        None => None,
    };
    // The side file of the cases (a results file): written, case after case, where the cases are handed on.
    let cases_path = output
        .as_ref()
        .filter(|_| folder.is_none())
        .map(|out| with_suffix(out, ".cases.part"));
    let cases_file = match &cases_path {
        Some(path) => {
            let file =
                std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
            Some(CasesFile {
                writer: std::io::BufWriter::with_capacity(CASES_BUFFER, file),
                written: 0,
                only: only.clone(),
            })
        }
        None => None,
    };
    let threads_given = options.resources.threads();
    let mut handing = Handing::new(threads_given, timing, cases_file);
    let run = osab_engine::run_each_with(
        &osab_mesh::StandardMesher,
        &model,
        None,
        &options,
        &mut |case| {
            if options.stop_requested() {
                return Err(osab_solver::Error::Invalid("stopped".into()));
            }
            // What the command line does with a case here: its summary line, and the results folder. The
            // results file's side file is written where the case is handed on.
            let filter_time = osab_solver::timing::Span::new("results: filtering and summary");
            // A case with steps: one line, with its maximum (not one per saved step).
            use osab_solver::results::{Saved, Step};
            let mut to_file = true;
            match (case.saved, case.step) {
                (None, _) => lines
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(summary_line(&case)),
                // A history case: its steps go into the results folder only.
                (Some(Saved::History), _) if folder_sink.is_none() => to_file = false,
                (Some(Saved::Bounds { count }), Some(Step::Max)) if case.level.is_none() => lines
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(format!("  history case {}: {count} sample(s)", case.id)),
                (Some(Saved::Bounds { count }), Some(Step::Max)) => lines
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(format!(
                        "  case {}: {count} saved step(s), to load level {:.6}{}",
                        case.id,
                        case.level.unwrap_or(1.0),
                        case.stopped
                            .as_ref()
                            .map_or_else(String::new, |why| format!("; STOPPED: {why}"))
                    )),
                _ => {}
            }
            drop(filter_time);
            if let Some(sink) = &folder_sink {
                let _write_time = osab_solver::timing::Span::new("writing: results folder");
                sink.case(&case).map_err(osab_solver::Error::Write)?;
            }
            handing
                .hand_on((case, to_file))
                .map_err(osab_solver::Error::Invalid)
        },
    );
    // Release the sink reference from options so the writer drops cleanly on error.
    options.history_sink = None;
    // Every case is written and freed before anything more is printed.
    let handed = handing.finish();
    // A run that stops removes the side file and says how far it got.
    let results = match run {
        Ok(results) => results,
        Err(e) => {
            drop(handed);
            if let Some(path) = &cases_path {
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
            if matches!(&e, osab_solver::Error::Invalid(message) if message == "stopped") {
                return Err("stopped".into());
            }
            return Err(format!("{e}{hint}"));
        }
    };
    let (cases_file, handing_times) = handed.inspect_err(|_| {
        if let Some(path) = &cases_path {
            let _ = std::fs::remove_file(path);
        }
    })?;
    clock.lap("run (total)");
    // The buckling cases: their factors.
    let mut lines = lines.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for b in &results.buckling {
        let factors: Vec<String> = b
            .modes
            .iter()
            .map(|m| format!("{:.6e}", m.factor))
            .collect();
        lines.push(format!(
            "  buckling case {}: factor(s) {}",
            b.id,
            factors.join(", ")
        ));
    }

    print_summary(&input, &model, &results.notes, &lines);
    clock.lap("summary");
    if let (Some(dir), Some(sink)) = (&folder, folder_sink) {
        sink.finish(&model, results)?;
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
    } else if let (Some(out), Some(cases_path), Some(cases_file)) =
        (output, &cases_path, cases_file)
    {
        let size = join_results_file(&out, &results, cases_path, cases_file, threads_given > 1)?;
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
        if !handing_times.is_empty() {
            print!(
                "time on the thread writing and freeing the cases (while the next were made):\n{}",
                osab_solver::timing::report(&handing_times)
            );
        }
        #[cfg(feature = "mem-profile")]
        println!(
            "most memory in use at any time: {:.2} GB",
            mem::highest() as f64 / (1024.0 * 1024.0 * 1024.0)
        );
    }
    Ok(())
}

/// The side file's write buffer: a case is written in pieces this large (on the thread that writes the cases).
const CASES_BUFFER: usize = 1 << 20;

/// The results file's side file: each case written into it as an element of the results' `cases`.
struct CasesFile {
    writer: std::io::BufWriter<std::fs::File>,
    written: usize,
    /// `--only`: the parts of each case written.
    only: Option<Vec<String>>,
}

/// What is done with each case once the command line has summed it up, before it is freed.
trait Sink<T>: Send + 'static {
    fn take(&mut self, case: &mut T) -> Result<(), String>;
}

/// A case and whether it goes into the results file (a history case without a results folder does not).
impl Sink<(osab_solver::results::CaseResults, bool)> for Option<CasesFile> {
    fn take(
        &mut self,
        (case, to_file): &mut (osab_solver::results::CaseResults, bool),
    ) -> Result<(), String> {
        let (Some(file), true) = (self, *to_file) else {
            return Ok(());
        };
        if let Some(keep) = &file.only {
            keep_only(case, keep);
        }
        let _write_time = osab_solver::timing::Span::new("writing: case serialization");
        // Compact, as an element of the results' `cases`.
        (|| -> std::io::Result<()> {
            if file.written > 0 {
                file.writer.write_all(b",")?;
            }
            serde_json::to_writer(&mut file.writer, &*case)?;
            Ok(())
        })()
        .map_err(|e| format!("results file: {e}"))?;
        file.written += 1;
        Ok(())
    }
}

/// Hands each case on to its sink (written into the results file's side file), then frees it: on a thread of
/// its own while the next case is made, or here on one thread (and in the browser build there is no command
/// line). At most one case is on that thread: handing on the next waits for it. The cases reach the sink in
/// the order they are handed on.
struct Handing<T, S> {
    send: Option<std::sync::mpsc::SyncSender<T>>,
    thread: Option<std::thread::JoinHandle<Handed<S>>>,
    /// The sink when there is no thread.
    here: Option<S>,
}

/// What the handing thread gives back: its sink and its timing lines.
type Handed<S> = Result<(S, Vec<osab_solver::timing::Line>), String>;

const HANDING_STOPPED: &str =
    "the thread writing and freeing the cases' results stopped on an error";

impl<T: Send + 'static, S: Sink<T>> Handing<T, S> {
    /// `timing`: the thread records its own phases, given back by [`Handing::finish`].
    fn new(threads: usize, timing: bool, sink: S) -> Self {
        if threads <= 1 {
            return Handing {
                send: None,
                thread: None,
                here: Some(sink),
            };
        }
        let (send, cases) = std::sync::mpsc::sync_channel::<T>(0);
        let thread = std::thread::spawn(move || {
            if timing {
                osab_solver::timing::record();
            }
            let mut sink = sink;
            for mut case in cases {
                let done = sink.take(&mut case);
                drop(case);
                done?;
            }
            Ok((sink, osab_solver::timing::take()))
        });
        Handing {
            send: Some(send),
            thread: Some(thread),
            here: None,
        }
    }

    /// Hands `case` on. An error if it, or a case handed on before it, could not be taken: the thread has
    /// stopped and the run stops.
    fn hand_on(&mut self, mut case: T) -> Result<(), String> {
        if let Some(sink) = &mut self.here {
            let done = sink.take(&mut case);
            drop(case);
            return done;
        }
        let Some(send) = &self.send else {
            return Err(HANDING_STOPPED.to_string());
        };
        let sent = {
            let _wait =
                osab_solver::timing::Span::new("results: case handed to the freeing thread");
            send.send(case)
        };
        if let Err(std::sync::mpsc::SendError(case)) = sent {
            drop(case);
            self.send = None;
            return Err(self
                .join()
                .err()
                .unwrap_or_else(|| HANDING_STOPPED.to_string()));
        }
        Ok(())
    }

    fn join(&mut self) -> Handed<S> {
        let thread = self.thread.take().ok_or(HANDING_STOPPED)?;
        thread.join().map_err(|_| HANDING_STOPPED.to_string())?
    }

    /// Waits until every case is taken and freed: the sink back, with the thread's phases; or the first error.
    fn finish(mut self) -> Handed<S> {
        drop(self.send.take());
        if let Some(sink) = self.here.take() {
            return Ok((sink, Vec::new()));
        }
        let _wait = osab_solver::timing::Span::new("results: freeing thread joined");
        self.join()
    }
}

/// The run log written to `path` as the run goes, each line as it comes (`input`: the model, named in the first
/// line), with the progress lines of the cases solved step by step (a line per substep or step, so a run
/// stopped part way still says how far it got).
fn run_log(path: &Path, input: &Path) -> Result<osab_solver::log::RunLog, String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut file = std::io::LineWriter::new(file);
    let _ = writeln!(file, "model file: {}", input.display());
    Ok(osab_solver::log::RunLog::new(Box::new(move |line: &str| {
        // A log that cannot be written does not stop the run.
        let _ = writeln!(file, "{line}");
    }))
    .with_progress())
}

/// Reads the arguments of `osab solve`. The ones that steer the run (threads, order, memory, side by side)
/// go straight into `options`; the rest come back.
fn parse_args(args: &[String], options: &mut RunOptions) -> Result<SolveArgs, String> {
    let mut input = None;
    let mut output = None;
    let mut timing = false;
    let mut only: Option<Vec<String>> = None;
    let mut add = false;
    let mut log: Option<Option<PathBuf>> = None;
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" => output = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--timing" => timing = true,
            "--add" => add = true,
            "--resume" => options.resume = true,
            "--restart-every" => {
                options.restart_every = Some(
                    args.next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .and_then(|m| std::time::Duration::try_from_secs_f64(m * 60.).ok())
                        .filter(|d| !d.is_zero())
                        .ok_or("--restart-every needs a positive interval in minutes")?,
                );
            }
            // The file is the next argument when it ends in .log; else the log goes beside the model.
            "--log" => {
                let file = args.next_if(|a| a.to_ascii_lowercase().ends_with(".log"));
                log = Some(file.map(PathBuf::from));
            }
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
            "--histories-at-once" => {
                options.history_side_by_side = Setting::Value(crate::histories(args.next())?);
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
    if add
        && !output
            .as_ref()
            .is_some_and(|o| o.extension().is_some_and(|e| e == "results"))
    {
        return Err("--add: give the results folder to add to with -o <name>.results".into());
    }
    if (options.resume || options.restart_every.is_some())
        && !output
            .as_ref()
            .is_some_and(|o| o.extension().is_some_and(|e| e == "results"))
    {
        return Err("--resume and --restart-every need -o <name>.results".into());
    }
    let log = log.map(|file| file.unwrap_or_else(|| input.with_extension("log")));
    Ok(SolveArgs {
        input,
        output,
        timing,
        only,
        add,
        log,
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
        case.soil_pressures.clear();
    }
    if !keep("frames") {
        case.frames.clear();
    }
    if !keep("links") {
        case.links.clear();
        case.link_deformations.clear();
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
    cases_file: CasesFile,
    overlap: bool,
) -> Result<u64, String> {
    let head = serde_json::to_string(results).expect("results serialize");
    let key = ",\"cases\":";
    // Just after `"cases":`, before its `[]`.
    let at = head.find(&format!("{key}[]")).expect("results have cases") + key.len();
    let size = (|| -> std::io::Result<u64> {
        cases_file.writer.into_inner().map_err(|e| e.into_error())?;
        let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
        file.write_all(&head.as_bytes()[..at])?;
        file.write_all(b"[")?;
        if cases_file.written > 0 {
            copy_chunks(&mut std::fs::File::open(cases_path)?, &mut file, overlap)?;
        }
        file.write_all(b"]")?;
        file.write_all(&head.as_bytes()[at + 2..])?;
        file.flush()?;
        Ok(std::fs::metadata(out)?.len())
    })();
    let _ = std::fs::remove_file(cases_path);
    size.map_err(|e| format!("{}: {e}", out.display()))
}

/// Bytes copied at a time from the side file of the cases into the results file.
const COPY_CHUNK: usize = 8 << 20;

/// Copies what is left of `from` to `to`, [`COPY_CHUNK`] bytes at a time; with `overlap`, the next chunk is read
/// on another thread while one is written (two chunks in memory). The bytes and their order are the same either
/// way; an error on either side stops both.
fn copy_chunks(
    from: &mut (impl std::io::Read + Send),
    to: &mut impl Write,
    overlap: bool,
) -> std::io::Result<()> {
    if !overlap {
        let mut chunk = vec![0u8; COPY_CHUNK];
        loop {
            match fill(from, &mut chunk)? {
                0 => return Ok(()),
                n => to.write_all(&chunk[..n])?,
            }
        }
    }
    let (empty_send, empty) = std::sync::mpsc::sync_channel::<Vec<u8>>(2);
    let (full_send, full) = std::sync::mpsc::sync_channel::<std::io::Result<(Vec<u8>, usize)>>(2);
    for _ in 0..2 {
        empty_send
            .send(vec![0u8; COPY_CHUNK])
            .expect("room for two chunks");
    }
    std::thread::scope(move |s| {
        s.spawn(move || {
            for mut chunk in empty {
                let read = fill(from, &mut chunk).map(|n| (chunk, n));
                let last = !matches!(read, Ok((_, n)) if n > 0);
                if full_send.send(read).is_err() || last {
                    return;
                }
            }
        });
        let written = (|| {
            for read in &full {
                let (chunk, n) = read?;
                if n == 0 {
                    return Ok(());
                }
                to.write_all(&chunk[..n])?;
                // The reader may have stopped already (it has read the end): the chunk is not needed.
                let _ = empty_send.send(chunk);
            }
            Err(std::io::Error::other("the side file's reader stopped"))
        })();
        // The reader ends once its channels are gone, before the scope waits for it.
        drop(empty_send);
        drop(full);
        written
    })
}

/// Reads into `chunk` until it is full or `from` ends; the bytes read.
fn fill(from: &mut impl std::io::Read, chunk: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < chunk.len() {
        match from.read(&mut chunk[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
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
    if let Some(why) = osab_solver::combine::not_run_why(case.stopped.as_deref()) {
        return format!("  {name}: not run ({why})");
    }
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

#[cfg(test)]
mod tests {
    use super::{copy_chunks, Handing, Sink, COPY_CHUNK};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn direct_set() -> super::Model {
        use serde_json::json;
        let histories: Vec<_> = (0..5)
            .map(|i| {
                json!({
                    "id": format!("H{i}"), "type": "direct", "nonlinear": i > 0,
                    "loads": [{"dir":"X","function":"pulse","scale": 1.0 + i as f64 * 0.1}],
                    "steps": {"count": 30, "dt": 0.005},
                    "output": {"snapshots":{"at_peak_of":["top"], "times":[0.05]}}
                })
            })
            .collect();
        super::Model::from_json(&json!({
            "version":5, "materials":[], "sections":[], "frames":[],
            "nodes":[{"id":"A"},{"id":"B","x":1}],
            "supports":[{"node":"A","fix":"fixed"},{"node":"B","fix":["uy","uz","rx","ry","rz"]}],
            "links":[{"id":"L","type":"linear","nodes":["A","B"],"property":"PL"},
                     {"id":"S","type":"linear","nodes":["A","B"],"property":"K"}],
            "link_properties":[{"id":"PL","stiffness":{"U1":2000},"nonlinear":{"U1":{
                "law":"plastic","hysteresis":"kinematic",
                "points":[[-0.04,-11],[-0.02,-30],[-0.01,-20],[0,0],[0.01,20],[0.02,30],[0.04,10]]
            }}},{"id":"K","stiffness":{"U1":3000}}],
            "masses":[{"node":"B","ux":1}],
            "mass_sources":[{"id":"J","elements":false,"joint_masses":true},
                            {"id":"E","elements":true,"joint_masses":false}],
            "monitors":[{"id":"top","joint":"B","dof":"UX"}],
            "time_functions":[{"id":"pulse","points":[[0,0],[0.01,80],[0.05,80],[0.08,0],[0.15,0]]}],
            "history_cases":histories,
            "load_combinations":[
                {"id":"ENV","type":"envelope","items":[{"case":"H0","scale":1},{"case":"H2","scale":1}]},
                {"id":"MEAN","type":"mean","of":"peaks","items":[{"case":"H1","scale":1},{"case":"H4","scale":1}]}
            ]
        }).to_string()).unwrap()
    }

    #[test]
    fn restart_flags_and_usage() {
        let parse = |args: &str| {
            let mut options = super::RunOptions::default();
            super::parse_args(
                &args
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
                &mut options,
            )
            .map(|_| options)
        };
        let options = parse("model.osab -o run.results --resume --restart-every 0.5").unwrap();
        assert!(options.resume);
        assert_eq!(
            options.restart_every,
            Some(std::time::Duration::from_secs(30))
        );
        let off = parse("model.osab").unwrap();
        assert!(!off.resume && off.restart_every.is_none());
        for value in ["0", "-1", "NaN", "inf", "1e99", "bad", ""] {
            assert!(parse(&format!(
                "model.osab -o run.results --restart-every {value}"
            ))
            .is_err());
        }
        assert!(parse("model.osab --resume").is_err());
        assert!(parse("model.osab -o run.json --restart-every 2").is_err());
        for flag in ["--resume", "--restart-every MIN", "Ctrl-C"] {
            assert!(super::USAGE.contains(flag));
        }
    }

    fn history_options(n: usize) -> super::RunOptions {
        let mut options = super::RunOptions::default();
        super::parse_args(
            &[
                "model.osab".into(),
                "--threads".into(),
                "6".into(),
                "--memory".into(),
                "8".into(),
                "--histories-at-once".into(),
                n.to_string(),
            ],
            &mut options,
        )
        .unwrap();
        assert_eq!(options.history_side_by_side(), n);
        options
    }

    #[test]
    fn direct_histories_release_the_same_values_notes_and_log_in_order() {
        use std::sync::Mutex;
        let model = direct_set();
        let run = |n| {
            let mut options = history_options(n);
            let lines = Arc::new(Mutex::new(Vec::new()));
            let seen = lines.clone();
            options.log = osab_solver::log::RunLog::new(Box::new(move |line| {
                let text = line.split_once(" s] ").map_or(line, |(_, body)| body);
                seen.lock().unwrap().push(text.to_owned());
            }))
            .with_progress();
            let mut values = Vec::new();
            osab_solver::timing::record();
            let results = osab_solver::analyze_with(&model, &options, &mut |case| {
                let bits: Vec<_> = osab_solver::combine::values(&case)
                    .into_iter()
                    .map(f64::to_bits)
                    .collect();
                values.push((case.id.clone(), bits, serde_json::to_vec(&case).unwrap()));
                Ok(())
            })
            .unwrap();
            let phases = osab_solver::timing::take();
            assert!(phases.iter().any(|line| matches!(line, osab_solver::timing::Line::Phase {name, count:4,..} if name=="history: direct nonlinear")));
            options.log.finish(&[], None);
            let lines = lines.lock().unwrap();
            let plans: Vec<_> = lines
                .iter()
                .filter(|s| s.starts_with("Direct histories:"))
                .collect();
            assert_eq!(plans.len(), 1);
            let count = if n == 0 { 5 } else { n };
            assert!(
                plans[0].contains(&format!("{count} at once, 1 threads each")),
                "{plans:?}"
            );
            let once = |s: &&String| s.contains("past C the kinematic law");
            assert_eq!(
                results.notes.iter().filter(once).count(),
                1,
                "{:?}",
                results.notes
            );
            assert_eq!(lines.iter().filter(once).count(), 1);
            assert!(values.iter().any(|v| v.0 .0 == "ENV"));
            assert!(values.iter().any(|v| v.0 .0 == "MEAN"));
            let summaries: Vec<_> = lines
                .iter()
                .filter(|s| {
                    s.contains("direct nonlinear")
                        || s.contains("direct linear")
                        || s.contains("past C")
                        || s.contains("direct history H")
                })
                .cloned()
                .collect();
            (values, results.notes, summaries)
        };
        let one = run(1);
        assert_eq!(one, run(0));
        assert_eq!(one, run(3));
    }

    #[test]
    fn direct_history_error_keeps_the_serial_prefix() {
        let mut model = direct_set();
        model.history_cases[2].mass_source = Some(osab_solver::Id("E".into()));
        let run = |n| {
            let mut cases = Vec::new();
            let error = osab_solver::analyze_with(&model, &history_options(n), &mut |case| {
                cases.push((case.id.clone(), serde_json::to_vec(&case).unwrap()));
                Ok(())
            })
            .unwrap_err();
            (cases, error.to_string())
        };
        let one = run(1);
        assert!(
            one.1.contains("history case H2") && one.1.contains("no mass"),
            "{}",
            one.1
        );
        assert!(one.0.iter().any(|c| c.0 .0 == "H1"));
        assert!(one.0.iter().all(|c| matches!(c.0 .0.as_str(), "H0" | "H1")));
        assert_eq!(one, run(0));
        assert_eq!(one, run(3));
    }

    #[test]
    fn direct_history_folders_match_byte_for_byte() {
        use std::collections::BTreeMap;
        use std::fs;
        use std::path::{Path, PathBuf};
        fn files(root: &Path, dir: &Path, result: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(root, &path, result);
                } else {
                    result.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        let root = std::env::temp_dir().join(format!(
            "osab-history-set-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let input = root.join("model.osab");
        fs::write(&input, serde_json::to_vec(&direct_set()).unwrap()).unwrap();
        let run = |n| {
            let dir = root.join(format!("set{n}.results"));
            super::solve(
                &[
                    input.to_str().unwrap().into(),
                    "-o".into(),
                    dir.to_str().unwrap().into(),
                ],
                history_options(n),
            )
            .unwrap();
            let mut contents = BTreeMap::new();
            files(&dir, &dir, &mut contents);
            contents
        };
        let one = run(1);
        assert!(one.contains_key(Path::new("index.json")) && one.contains_key(Path::new("u.bin")));
        assert!(one.keys().any(|p| p.starts_with("cases")));
        for n in [0, 3] {
            let other = run(n);
            assert!(one.keys().eq(other.keys()));
            for (file, bytes) in &one {
                assert!(other[file] == *bytes, "{} differs at {n}", file.display());
            }
        }
        eprintln!(
            "{} identical files, {} bytes",
            one.len(),
            one.values().map(Vec::len).sum::<usize>()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cli_restart_every_and_resume_match_uninterrupted() {
        use std::collections::BTreeMap;
        use std::fs;
        use std::path::{Path, PathBuf};
        fn files(root: &Path, dir: &Path, result: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(root, &path, result);
                } else {
                    result.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        let root = std::env::temp_dir().join(format!(
            "osab-cli-restart-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let input = root.join("model.osab");
        fs::write(&input, serde_json::to_vec(&direct_set()).unwrap()).unwrap();

        let base_dir = root.join("base.results");
        super::solve(
            &[
                input.to_str().unwrap().into(),
                "-o".into(),
                base_dir.to_str().unwrap().into(),
            ],
            history_options(1),
        )
        .unwrap();

        let per_dir = root.join("periodic.results");
        super::solve(
            &[
                input.to_str().unwrap().into(),
                "-o".into(),
                per_dir.to_str().unwrap().into(),
                "--restart-every".into(),
                "0.0001".into(),
            ],
            history_options(1),
        )
        .unwrap();

        // Stop immediately on the first substep, then resume via `--resume`.
        let res_dir = root.join("resumed.results");
        let stop_opt = history_options(1);
        stop_opt
            .stop
            .store(true, std::sync::atomic::Ordering::Release);
        let err = super::solve(
            &[
                input.to_str().unwrap().into(),
                "-o".into(),
                res_dir.to_str().unwrap().into(),
            ],
            stop_opt,
        )
        .unwrap_err();
        assert_eq!(err, "stopped");
        assert!(res_dir.join("cases/0/restart.bin").is_file());

        super::solve(
            &[
                input.to_str().unwrap().into(),
                "-o".into(),
                res_dir.to_str().unwrap().into(),
                "--resume".into(),
            ],
            history_options(1),
        )
        .unwrap();
        assert!(!res_dir.join("cases/0/restart.bin").exists());

        let read_all = |d: &Path| {
            let mut m = BTreeMap::new();
            files(d, d, &mut m);
            m
        };
        let expected = read_all(&base_dir);
        assert_eq!(expected, read_all(&per_dir));
        assert_eq!(expected, read_all(&res_dir));
        fs::remove_dir_all(root).unwrap();
    }

    /// Counts its drops; panics when dropped if told to.
    struct Counted(Arc<AtomicUsize>, usize, bool);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
            if self.2 {
                panic!("a panic while freeing");
            }
        }
    }

    /// Keeps the numbers it is handed; fails on `fail_at`.
    struct Seen(Vec<usize>, Option<usize>);

    impl Sink<Counted> for Seen {
        fn take(&mut self, case: &mut Counted) -> Result<(), String> {
            if self.1 == Some(case.1) {
                return Err(format!("case {} could not be written", case.1));
            }
            self.0.push(case.1);
            Ok(())
        }
    }

    #[test]
    fn every_case_is_taken_in_order_and_freed_before_finish_returns() {
        for threads in [1, 2, 16] {
            let freed = Arc::new(AtomicUsize::new(0));
            let mut handing = Handing::new(threads, false, Seen(Vec::new(), None));
            assert_eq!(handing.thread.is_some(), threads > 1);
            for k in 0..5 {
                handing.hand_on(Counted(freed.clone(), k, false)).unwrap();
            }
            let (seen, _) = handing.finish().unwrap();
            assert_eq!(seen.0, vec![0, 1, 2, 3, 4]);
            assert_eq!(freed.load(Ordering::SeqCst), 5);
        }
    }

    #[test]
    fn a_case_that_cannot_be_written_stops_the_run() {
        for threads in [1, 2] {
            let freed = Arc::new(AtomicUsize::new(0));
            let mut handing = Handing::new(threads, false, Seen(Vec::new(), Some(1)));
            handing.hand_on(Counted(freed.clone(), 0, false)).unwrap();
            // On the thread the error shows when the next case is handed on, or at the end.
            let mut error = handing.hand_on(Counted(freed.clone(), 1, false)).err();
            for k in 2..4 {
                if error.is_some() {
                    break;
                }
                error = handing.hand_on(Counted(freed.clone(), k, false)).err();
            }
            let end = handing.finish();
            let error = error.or(end.err()).expect("an error");
            assert!(error.contains("case 1 could not be written"), "{error}");
        }
    }

    #[test]
    fn a_panic_while_freeing_is_an_error_not_a_hang() {
        let freed = Arc::new(AtomicUsize::new(0));
        let mut handing = Handing::new(2, false, Seen(Vec::new(), None));
        handing.hand_on(Counted(freed.clone(), 0, true)).unwrap();
        // The thread has stopped: handing on the next case is an error (the case is freed here).
        assert!(handing.hand_on(Counted(freed.clone(), 1, false)).is_err());
        assert!(handing.finish().is_err());
        assert_eq!(freed.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn chunks_copy_every_byte_in_order() {
        for n in [0, 1, 1000, COPY_CHUNK - 1, COPY_CHUNK, 2 * COPY_CHUNK + 3] {
            let bytes: Vec<u8> = (0..n).map(|k| (k * 7 + k / 251) as u8).collect();
            for overlap in [false, true] {
                let mut out = b"head".to_vec();
                copy_chunks(&mut &bytes[..], &mut out, overlap).unwrap();
                assert!(
                    out[..4] == *b"head" && out[4..] == bytes[..],
                    "{n} {overlap}"
                );
            }
        }
    }

    /// Gives `n` bytes, then an error.
    struct Breaks(usize);

    impl std::io::Read for Breaks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0 == 0 {
                return Err(std::io::Error::other("the disk is gone"));
            }
            let k = buf.len().min(self.0);
            self.0 -= k;
            Ok(k)
        }
    }

    /// Takes `n` bytes, then fails.
    struct Full(usize);

    impl std::io::Write for Full {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if buf.len() > self.0 {
                return Err(std::io::Error::other("the disk is full"));
            }
            self.0 -= buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_copy_that_fails_on_either_side_is_an_error_not_a_hang() {
        for overlap in [false, true] {
            let mut out = Vec::new();
            let e = copy_chunks(&mut Breaks(3 * COPY_CHUNK + 5), &mut out, overlap).unwrap_err();
            assert_eq!(e.to_string(), "the disk is gone");
            let bytes = vec![1u8; 5 * COPY_CHUNK];
            let e = copy_chunks(&mut &bytes[..], &mut Full(COPY_CHUNK + 1), overlap).unwrap_err();
            assert_eq!(e.to_string(), "the disk is full");
        }
    }

    #[test]
    fn summary_line_reports_not_run_case_and_combination() {
        let model = super::Model::from_json(include_str!(
            "../../engine/tests/fixtures/d1/hinge_stop.json"
        ))
        .unwrap();
        let results = osab_engine::run(&model).unwrap();
        let after = results
            .cases
            .iter()
            .find(|c| c.id == "AFTER".into())
            .expect("AFTER case");
        assert_eq!(
            super::summary_line(after),
            "  AFTER: not run (BUILD stopped in stage S3_INC)"
        );

        let mut combo = after.clone();
        combo.id = "U_AFTER".into();
        combo.equilibrium = None;
        assert_eq!(
            super::summary_line(&combo),
            "  U_AFTER: not run (BUILD stopped in stage S3_INC)"
        );

        let unstaged = results
            .cases
            .iter()
            .find(|c| c.id == "INC_UNSTAGED".into())
            .expect("INC_UNSTAGED case");
        assert!(
            super::summary_line(unstaged).starts_with("  case INC_UNSTAGED:"),
            "{}",
            super::summary_line(unstaged)
        );
    }
}
