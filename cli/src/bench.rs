use std::path::{Path, PathBuf};

use osab_solver::{bench, Model, RunOptions, Setting};

use crate::{order, threads, USAGE};

pub(super) fn run_bench(args: &[String], mut options: RunOptions) -> Result<(), String> {
    let mut root = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--threads" => options.resources.threads = Setting::Value(threads(it.next())?),
            "--order" => options.resources.order = Setting::Value(order(it.next())?),
            _ if root.is_none() => root = Some(PathBuf::from(a)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let root = root.unwrap_or_else(|| Path::new("tests/benchmarks").to_path_buf());
    let run = |m: &Model| {
        osab_engine::run_with(&osab_mesh::StandardMesher, m, None, &options)
            .map_err(|e| e.to_string())
    };
    let checks = bench::run_all(&root, &run)?;
    print!("{}", bench::report(&checks));
    if checks.iter().all(|c| c.pass) {
        let skipped = checks.iter().filter(|c| c.skipped.is_some()).count();
        if skipped == 0 {
            println!("\nall {} values within tolerance", checks.len());
        } else {
            println!(
                "\nall {} checked values within tolerance; {skipped} rows not checked (by reason above)",
                checks.len() - skipped
            );
        }
        Ok(())
    } else {
        Err("some benchmark values are outside tolerance".into())
    }
}
