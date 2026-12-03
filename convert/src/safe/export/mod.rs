//! OSAB model -> SAFE text (CONVERTER_PLAN.md, sections 5 and 7).
//!
//! First [`prepared`] makes the model this exporter writes: frames in the end order, loads held by cases moved
//! into patterns, and everything the tables cannot take yet taken out and reported as **not written** (with
//! the task that will write it). The writers then write that model completely, in the model's own units, so
//! importing the text gives it back (`convert/tests/roundtrip.rs`, object by object, by position). Tables come
//! in alphabetical order as the program writes them, without GUIDs. The objects keep their OSAB ids as unique
//! names; every joint row carries `"Is Auto Point"=No IsSpecial=No` (without them the program skips the row and
//! everything on that joint: SOURCES, *SAFE text models*).
//!
//! Written (task S2): materials, frame sections (rectangles, circles, I shapes, general), slab and wall
//! properties, points, frames (beams, braces and columns by their slope), floors and walls (by their slope),
//! restraints, the section, end offset and angle assignments, load patterns with their joint, distributed frame and uniform
//! area loads in global directions, linear static cases and combinations. The whole model, or the chosen
//! stories (`--stories`, [`prepare::stories`]): several levels go into one file, which the program analyses together.

mod defs;
mod objects;
mod prepare;
mod writes;

use osab_solver::Model;

pub use prepare::prepared;

use self::objects::Objects;
use crate::report::Report;
use crate::text::format_number;
use crate::ExportOptions;

/// The version written in `PROGRAM CONTROL` (the one the fixtures are checked with).
pub const VERSION: &str = "23.3.2";

/// The model's top-level parts this exporter writes; the round-trip tests compare exactly these.
pub const WRITTEN: &[&str] = &[
    "version",
    "title",
    "units",
    "materials",
    "sections",
    "area_sections",
    "nodes",
    "frames",
    "areas",
    "supports",
    "load_patterns",
    "load_cases",
    "load_combinations",
    "mesh",
    "springs",
    "line_spring_props",
    "area_spring_props",
    "cracking",
    "beam_torsion_factor",
];

/// The joint directions in the restraint table's order.
const DOFS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

/// Units the program's `CurrUnits` knows: force, length, temperature.
fn units_text(m: &Model) -> Option<String> {
    let force = match m.units.force.to_ascii_lowercase().as_str() {
        "kn" => "kN",
        "n" => "N",
        "kip" => "kip",
        "lb" => "lb",
        "tonf" => "tonf",
        "kgf" => "kgf",
        _ => return None,
    };
    let (length, temp) = match m.units.length.to_ascii_lowercase().as_str() {
        "m" => ("m", "C"),
        "mm" => ("mm", "C"),
        "cm" => ("cm", "C"),
        "in" => ("in", "F"),
        "ft" => ("ft", "F"),
        _ => return None,
    };
    Some(format!("{force}, {length}, {temp}"))
}

fn number(v: f64) -> String {
    format_number(v)
}

fn yes(v: bool) -> &'static str {
    if v {
        "Yes"
    } else {
        "No"
    }
}

/// The rows of one table, by field and value.
struct Rows(Vec<Vec<(String, String)>>);

impl Rows {
    fn new() -> Rows {
        Rows(Vec::new())
    }

    fn push(&mut self, fields: Vec<(&str, String)>) {
        self.0.push(
            fields
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        );
    }
}

pub fn export(model: &Model, opts: &ExportOptions) -> (String, Report) {
    let (m, mut report) = prepared(model, opts);
    crate::notes::safe_walls(&m, &mut report);
    report.source.format = "safe-text".into();
    report.source.program = "SAFE".into();
    report.source.version = VERSION.into();
    let units = units_text(&m).unwrap_or_else(|| "kN, m, C".into());
    report.source.units = units.split(", ").map(str::to_string).collect();
    report.source.encoding = "UTF-8".into();

    let (definitions, walled, deck_ids) = defs::definitions(&m, &units, &mut report);
    let objects = Objects {
        connectivity: objects::connectivity(&m, &walled, &deck_ids, &mut report),
        springs: objects::springs(&m),
        insertions: objects::insertions(&m),
    };
    let loads = writes::loads(&m, &mut report);
    writes::finish(m, report, units, definitions, objects, loads)
}
