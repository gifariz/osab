use std::path::PathBuf;

use osab_solver::{api, RunOptions, Setting};

use crate::{memory, order, threads, USAGE};

pub(super) fn mesh(args: &[String], mut options: RunOptions) -> Result<(), String> {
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
            "--histories-at-once" => {
                options.history_side_by_side = Setting::Value(crate::histories(it.next())?)
            }
            "--threads" => options.resources.threads = Setting::Value(threads(it.next())?),
            "--order" => options.resources.order = Setting::Value(order(it.next())?),
            "--memory" => options.resources.available = Setting::Value(Some(memory(it.next())?)),
            _ if input.is_none() => input = Some(PathBuf::from(a)),
            _ => return Err(USAGE.to_string()),
        }
    }
    let input = input.ok_or(USAGE)?;
    let (model, _) = osab_engine::records::read_model(&input)?;
    if timing {
        osab_solver::timing::record();
    }
    let mesh_and_report = || {
        let m = osab_engine::mesh_drawn(&osab_mesh::StandardMesher, &model);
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
        // Every area marked as one element, so that solving the file meshes nothing again.
        let file = osab_mesh::analysis_file(&m.model);
        let checks = |m: &osab_solver::Model| m.acceptance.as_ref().map_or(0, |a| a.checks.len());
        let left_out = checks(&m.model) - checks(&file);
        if left_out > 0 {
            println!(
                "note: {left_out} acceptance check(s) left out of the analysis model: they name frames cut in pieces or capacity-only hinges"
            );
        }
        let json = api::model_to_json(&file);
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
        let e = osab_solver::estimate_with(&m.model, &options).map_err(|e| {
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
        println!("{}", e.describe_with(&options.memory).trim_start());
        if let Some(note) = e.note() {
            println!("note: {note}");
        }
    }
    Ok(())
}
