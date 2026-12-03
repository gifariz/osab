use std::io::Read;

use crate::USAGE;

/// Prints {"ok": value} or {"error": report}; both count as a successful run.
pub(super) fn run_api(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or_default();
    if !osab_engine::commands::COMMANDS.contains(&command) {
        return Err(USAGE.to_string());
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    println!("{}", osab_engine::commands::call(command, &text, None));
    Ok(())
}
