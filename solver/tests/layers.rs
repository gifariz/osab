//! The solver's layers: which module of `solver/src` imports which.
//!
//! Every file under `solver/src` is read; its imports of other modules of the crate are listed (`use crate::…`,
//! `use super::…` that leaves the file, paths written inline such as `crate::wind::frame_loads(…)`, and a
//! `mod.rs` or `lib.rs` naming its own child modules) and compared with [`ALLOWED`]. The test fails when a module
//! imports one that is not on its row, and also when a row names an import that no longer exists, so the list
//! can only shrink and is always exact.
//!
//! - A module is a file: `lib.rs` is `crate`, `loads/wind/mod.rs` is `loads::wind`, and
//!   `elements/frame.rs` is `elements::frame`. A module written inline in a file (`mod dense { … }`) belongs to
//!   its file.
//! - An import is named by the module that holds what is imported. A name re-exported by a `pub use` is
//!   followed to where it is defined: `crate::analyze` is an import of `run`, `crate::Error` (defined in
//!   `lib.rs`) one of `crate`. So when a step of the modular plan moves a file and keeps its old path by a
//!   re-export, the rows name the new module.
//! - Imports made only by tests (inside `#[cfg(test)]`) are listed as `"name (tests)"`.
//! - Comments, doc links and strings are not read.
//! - A path through a module name brought in by `use` is followed: after `use crate::elements;`,
//!   `elements::frame::Hinges` is an import of `elements::frame`.
//!
//! When a file moves (plan 2.1), rename its row and the entries naming it. When a module stops importing one,
//! delete the entry. The cross-layer rules describe the normal production dependencies. Any other production
//! import needs a specific reason in the exceptions as well as its exact file-level entry.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Today's imports, module by module (row: the module, then the modules it imports).
const ALLOWED: &[(&str, &[&str])] = &[
    (
        "api",
        &[
            "check::spectrum",
            "crate",
            "model",
            "model::spectrum",
            "results::types",
            "run",
        ],
    ),
    (
        "bench",
        &[
            "elements",
            "model",
            "model::areas",
            "model::joints",
            "recovery::piers",
            "recovery::stories",
            "results::types",
        ],
    ),
    (
        "cases",
        &[
            "crate",
            "numerics::sparse",
            "numerics::timing",
            "recovery",
            "results::combine",
            "results::later",
            "results::types",
        ],
    ),
    (
        "cases::linear",
        &[
            "cases",
            "crate",
            "geometry",
            "loads",
            "loads::seismic",
            "loads::wind",
            "model",
            "model::cases",
            "results::later",
            "results::types",
            "run::memory",
        ],
    ),
    (
        "cases::modal",
        &[
            "cases::stiffness",
            "constraints::rigid",
            "crate",
            "geometry",
            "geometry::axes",
            "loads",
            "model",
            "model::cases",
            "model::joints",
            "numerics::eigen",
            "numerics::ritz",
            "numerics::sparse",
            "numerics::timing",
            "results::types",
            "structure",
            "structure::mass",
            "structure::numbering",
        ],
    ),
    (
        "cases::pdelta",
        &[
            "cases::pdelta::geometric",
            "cases::stiffness",
            "constraints::followers",
            "constraints::rigid",
            "crate",
            "elements",
            "elements::frame",
            "geometry",
            "geometry::arms",
            "geometry::axes",
            "loads",
            "model::cases",
            "numerics::sparse",
            "numerics::timing",
            "results::later",
            "structure",
            "structure::blocks",
            "structure::element",
            "structure::frame_el",
            "structure::numbering",
            "structure::shell_el",
        ],
    ),
    (
        "cases::pdelta::geometric",
        &["elements", "geometry", "model"],
    ),
    (
        "cases::reanalysis",
        &[
            "crate",
            "model",
            "model::sections",
            "numerics::timing",
            "prepare",
            "recovery",
            "results::types",
            "run",
            "run::options",
            "run::setup",
            "structure::build",
        ],
    ),
    (
        "cases::rigidity",
        &["geometry", "model", "numerics::sparse", "structure"],
    ),
    (
        "cases::spectrum",
        &[
            "cases",
            "cases::spectrum::rule",
            "constraints::diaphragm",
            "crate",
            "elements",
            "geometry",
            "loads::frames",
            "model",
            "results::combine",
            "results::later",
            "results::types",
        ],
    ),
    (
        "cases::spectrum::rule",
        &["check::spectrum", "loads::seismic::kds", "model::spectrum"],
    ),
    (
        "cases::stiffness",
        &[
            "cases::pdelta::geometric",
            "constraints::followers",
            "crate",
            "geometry",
            "model (tests)",
            "model::cases",
            "model::joints",
            "numerics::sparse",
            "numerics::timing",
            "results::later",
            "results::types",
            "structure",
            "structure::blocks",
            "structure::plating",
        ],
    ),
    ("check", &["crate", "model"]),
    (
        "check::areas",
        &[
            "check",
            "constraints::rigid",
            "crate",
            "geometry::area",
            "geometry::axes",
            "model",
            "model::areas",
            "model::frames",
            "model::joints",
            "model::materials",
        ],
    ),
    (
        "check::cases",
        &[
            "check",
            "check::spectrum",
            "crate",
            "model",
            "model::cases",
            "model::joints",
            "model::patterns",
        ],
    ),
    (
        "check::labels",
        &["check", "constraints::diaphragm", "crate", "model"],
    ),
    (
        "check::loads",
        &[
            "check",
            "crate",
            "model",
            "model::areas",
            "model::cases",
            "model::frames",
            "model::joints",
            "model::loads",
        ],
    ),
    (
        "check::members",
        &[
            "check",
            "crate",
            "model",
            "model::frames",
            "model::joints",
            "model::links",
            "model::materials",
            "model::sections",
        ],
    ),
    (
        "check::patterns",
        &[
            "check",
            "crate",
            "model",
            "model::cases",
            "model::lateral::seismic",
            "model::lateral::wind",
            "model::patterns",
        ],
    ),
    (
        "check::properties",
        &[
            "crate",
            "model",
            "model::areas",
            "model::frames",
            "model::joints",
            "model::materials",
            "model::sections",
        ],
    ),
    ("check::seismic", &["model", "model::lateral::seismic"]),
    ("check::settings", &["check", "crate", "model"]),
    (
        "check::spectrum",
        &["crate", "loads::seismic::kds", "model", "model::spectrum"],
    ),
    ("check::wind", &["model", "model::lateral::wind"]),
    ("constraints", &[]),
    (
        "constraints::diaphragm",
        &["crate", "model", "model::links", "results::types"],
    ),
    (
        "constraints::followers",
        &["geometry", "structure::shell_el"],
    ),
    (
        "constraints::links",
        &["constraints::rigid", "elements::link"],
    ),
    (
        "constraints::rigid",
        &[
            "constraints::diaphragm",
            "crate",
            "geometry::axes",
            "model",
            "model::links",
        ],
    ),
    ("cracked", &["model::cracking", "prepare::patterns"]),
    (
        "crate",
        &[
            "cases::pdelta::geometric",
            "cases::reanalysis",
            "cases::spectrum::rule",
            "constraints::rigid",
            "geometry::area",
            "geometry::arms",
            "geometry::axes",
            "loads::seismic",
            "loads::wind",
            "model",
            "numerics::eigen",
            "numerics::order",
            "numerics::parallel",
            "numerics::resources",
            "numerics::ritz",
            "numerics::sparse",
            "numerics::timing",
            "recovery::stories",
            "results::combine",
            "results::later",
            "results::types",
            "run",
            "run::context",
            "run::estimate",
            "run::memory",
            "run::options",
            "run::replay",
            "structure::mass",
            "structure::numbering",
        ],
    ),
    ("diaphragm", &["constraints::diaphragm", "loads::user_wind"]),
    (
        "elements",
        &[
            "elements::frame",
            "elements::profile",
            "elements::truss",
            "model::frames",
        ],
    ),
    (
        "elements::edge",
        &["elements", "geometry", "geometry::axes", "model::frames"],
    ),
    ("elements::frame", &["elements", "model::frames"]),
    ("elements::link", &["geometry::axes"]),
    (
        "elements::profile",
        &[
            "elements",
            "elements::frame (tests)",
            "model::frames (tests)",
        ],
    ),
    (
        "elements::shell",
        &[
            "elements::shell_thick",
            "elements::shell_tri",
            "geometry::area",
            "geometry::axes",
            "model::areas",
        ],
    ),
    ("elements::shell_thick", &[]),
    ("elements::shell_tri", &[]),
    ("elements::truss", &["elements"]),
    ("elements::wall_joint", &["geometry::axes"]),
    ("geometry", &[]),
    ("geometry::area", &["geometry::axes"]),
    ("geometry::arms", &["geometry::axes"]),
    ("geometry::axes", &[]),
    (
        "links",
        &["constraints::links", "elements::link", "structure::links"],
    ),
    (
        "loads",
        &[
            "constraints::diaphragm",
            "constraints::rigid",
            "crate",
            "elements",
            "elements::frame",
            "geometry",
            "geometry::axes",
            "loads::frames",
            "loads::rhs",
            "loads::seismic::elf",
            "loads::user_wind",
            "loads::wind",
            "loads::wind::kds_dynamic",
            "model",
            "model::cases",
            "model::joints",
            "model::loads",
            "results::types",
            "structure::frame_el",
            "structure::numbering",
            "structure::shell_el",
        ],
    ),
    (
        "loads::frames",
        &["elements", "geometry::axes", "model::loads"],
    ),
    (
        "loads::rhs",
        &[
            "constraints::rigid",
            "elements::frame",
            "geometry",
            "geometry::arms",
            "geometry::axes",
            "loads",
            "structure::frame_el",
        ],
    ),
    (
        "loads::seismic",
        &[
            "loads::seismic::asce",
            "loads::seismic::elf",
            "loads::seismic::kds",
            "model",
            "model::lateral::seismic",
        ],
    ),
    ("loads::seismic::asce", &[]),
    (
        "loads::seismic::elf",
        &[
            "constraints::diaphragm",
            "crate",
            "loads::seismic",
            "loads::seismic::asce",
            "loads::seismic::spectrum_static",
            "model",
            "model::lateral::seismic",
            "results::types",
        ],
    ),
    ("loads::seismic::kds", &["loads::seismic::asce"]),
    (
        "loads::seismic::spectrum_static",
        &[
            "constraints::diaphragm",
            "crate",
            "loads::seismic",
            "loads::seismic::asce",
            "loads::seismic::elf",
            "loads::seismic::kds",
            "model",
            "model::lateral::seismic",
            "results::types",
        ],
    ),
    (
        "loads::user_wind",
        &[
            "constraints::diaphragm",
            "crate",
            "model",
            "model::patterns",
        ],
    ),
    (
        "loads::wind",
        &[
            "constraints::diaphragm",
            "crate",
            "loads::seismic",
            "loads::wind::areas",
            "loads::wind::asce",
            "loads::wind::kds",
            "loads::wind::kds_dynamic",
            "loads::wind::profile",
            "model",
            "model::lateral::wind",
            "results::types",
        ],
    ),
    (
        "loads::wind::areas",
        &[
            "constraints::diaphragm",
            "crate",
            "geometry::axes",
            "loads::seismic",
            "loads::wind::kds",
            "loads::wind::profile",
            "model",
            "model::joints",
            "model::lateral::wind",
            "model::loads",
        ],
    ),
    ("loads::wind::asce", &["model::lateral::wind"]),
    (
        "loads::wind::kds",
        &[
            "constraints::diaphragm",
            "loads::wind",
            "loads::wind::kds_dynamic",
            "loads::wind::profile",
            "model",
            "model::lateral::wind",
        ],
    ),
    (
        "loads::wind::kds_dynamic",
        &[
            "constraints::diaphragm",
            "crate",
            "loads::wind",
            "loads::wind::kds",
            "loads::wind::profile",
            "model",
            "model::lateral::wind",
            "results::types",
        ],
    ),
    (
        "loads::wind::profile",
        &["loads::wind", "model", "model::lateral::wind"],
    ),
    (
        "model",
        &[
            "model::areas",
            "model::cases",
            "model::cracking",
            "model::frames",
            "model::joints",
            "model::labels",
            "model::links",
            "model::loads",
            "model::materials",
            "model::patterns",
            "model::sections",
            "model::spectrum",
            "model::walls",
        ],
    ),
    ("model::areas", &["model", "model::sections"]),
    (
        "model::cases",
        &[
            "model",
            "model::cracking",
            "model::joints",
            "model::lateral::seismic",
            "model::lateral::wind",
            "model::loads",
            "model::patterns",
        ],
    ),
    ("model::cracking", &["model"]),
    (
        "model::frames",
        &["model", "model::joints", "model::sections"],
    ),
    ("model::joints", &["model", "model::cases"]),
    ("model::labels", &["model"]),
    ("model::lateral", &[]),
    ("model::lateral::seismic", &["model"]),
    ("model::lateral::wind", &["model"]),
    ("model::links", &["model"]),
    ("model::loads", &["model"]),
    ("model::materials", &["model"]),
    (
        "model::patterns",
        &[
            "model",
            "model::lateral::seismic",
            "model::lateral::wind",
            "model::loads",
        ],
    ),
    ("model::sections", &["model", "model::cracking"]),
    ("model::spectrum", &["model"]),
    ("model::walls", &["geometry::axes", "model"]),
    ("numerics", &[]),
    (
        "numerics::eigen",
        &[
            "numerics::resources",
            "numerics::sparse",
            "numerics::timing",
        ],
    ),
    ("numerics::order", &[]),
    ("numerics::parallel", &["numerics::resources"]),
    ("numerics::resources", &["numerics::order"]),
    ("numerics::ritz", &["numerics::eigen", "numerics::sparse"]),
    (
        "numerics::sparse",
        &[
            "numerics::eigen (tests)",
            "numerics::order",
            "numerics::resources",
        ],
    ),
    ("numerics::timing", &[]),
    (
        "piers",
        &[
            "model::walls",
            "prepare::walls",
            "recovery::piers",
            "results::types",
        ],
    ),
    ("prepare", &["crate", "model"]),
    (
        "prepare::fitted_loads",
        &["model", "model::joints", "model::loads"],
    ),
    (
        "prepare::frame_props",
        &[
            "elements::profile",
            "elements::shell",
            "geometry::axes",
            "model",
            "model::areas",
            "model::frames",
            "model::joints",
            "model::materials",
            "model::sections",
        ],
    ),
    (
        "prepare::offsets",
        &["model", "model::frames", "model::joints"],
    ),
    (
        "prepare::orient",
        &[
            "geometry::area",
            "model",
            "model::frames",
            "model::joints",
            "model::links",
            "model::loads",
            "model::sections",
        ],
    ),
    (
        "prepare::patterns",
        &[
            "check",
            "crate",
            "loads::wind::areas",
            "model",
            "model::cases",
            "model::lateral::seismic",
            "model::lateral::wind",
            "model::loads",
            "model::patterns",
        ],
    ),
    ("prepare::run", &["crate", "model"]),
    (
        "prepare::walls",
        &[
            "constraints::diaphragm",
            "geometry::axes",
            "model",
            "model::labels",
            "model::walls",
        ],
    ),
    (
        "prepare::weight",
        &[
            "model",
            "model::areas",
            "model::cases",
            "model::frames",
            "model::joints",
            "model::loads",
        ],
    ),
    (
        "recovery",
        &[
            "elements",
            "geometry",
            "geometry::arms",
            "geometry::axes",
            "loads",
            "model",
            "model::cases",
            "numerics::timing",
            "prepare::walls",
            "recovery::balance",
            "recovery::piers",
            "recovery::stories",
            "results::later",
            "results::types",
            "structure",
            "structure::element",
        ],
    ),
    (
        "recovery::balance",
        &["geometry::axes", "loads", "results::types (tests)"],
    ),
    (
        "recovery::frames",
        &[
            "elements",
            "geometry::axes",
            "numerics::timing",
            "recovery",
            "results::combine",
            "results::types",
        ],
    ),
    (
        "recovery::links",
        &[
            "constraints::rigid",
            "elements::frame",
            "elements::link",
            "geometry",
            "geometry::axes",
            "model",
            "results::combine",
            "results::types",
        ],
    ),
    (
        "recovery::piers",
        &[
            "geometry",
            "geometry::axes",
            "model",
            "model::walls",
            "numerics::timing",
            "recovery",
            "results::types",
            "structure::element",
        ],
    ),
    (
        "recovery::primary",
        &[
            "constraints::links",
            "geometry",
            "geometry::axes",
            "loads",
            "model",
            "model::cases",
            "numerics::timing",
            "recovery",
            "recovery::balance",
            "recovery::links",
            "results::types",
            "structure::element",
            "structure::hidden",
        ],
    ),
    (
        "recovery::shells",
        &[
            "geometry",
            "geometry::arms",
            "numerics::timing",
            "recovery",
            "results::types",
        ],
    ),
    (
        "recovery::stories",
        &[
            "elements",
            "geometry",
            "geometry::axes",
            "model",
            "model::frames",
            "numerics::timing",
            "recovery",
            "recovery::primary",
            "results::types",
            "structure::element",
        ],
    ),
    ("results", &["results::types"]),
    (
        "results::combine",
        &[
            "crate",
            "elements",
            "elements::frame",
            "geometry::axes",
            "model",
            "model::cases",
            "numerics::timing",
            "recovery::stories",
            "results::parts",
            "results::types",
            "run (tests)",
            "run::memory",
        ],
    ),
    (
        "results::later",
        &["crate", "model", "results::types", "run::options"],
    ),
    ("results::parts", &["crate", "model", "run::memory"]),
    (
        "results::types",
        &[
            "constraints::diaphragm",
            "crate",
            "elements",
            "elements::frame",
            "geometry::axes",
            "model",
            "model::areas",
            "model::cases",
            "model::joints",
            "results::later",
        ],
    ),
    (
        "run",
        &[
            "cases",
            "cases::modal",
            "cases::pdelta",
            "cases::rigidity",
            "constraints::diaphragm",
            "crate",
            "elements",
            "geometry",
            "model",
            "model::cases",
            "numerics::resources",
            "numerics::timing",
            "prepare",
            "recovery",
            "results::combine",
            "results::later",
            "results::types",
            "run::memory",
            "run::options",
            "run::plan",
            "run::setup",
        ],
    ),
    (
        "run::context",
        &[
            "constraints::diaphragm",
            "crate",
            "geometry",
            "loads",
            "loads::wind",
            "model",
            "numerics::resources",
            "numerics::timing",
            "prepare",
            "recovery",
            "results::later",
            "results::types",
            "run",
            "run::options",
            "run::plan",
            "run::setup",
        ],
    ),
    (
        "run::estimate",
        &[
            "crate",
            "model",
            "numerics::timing",
            "prepare",
            "run::memory",
            "run::options",
            "run::plan",
            "run::setup",
        ],
    ),
    ("run::memory", &["crate", "numerics::resources"]),
    (
        "run::options",
        &[
            "numerics::resources",
            "results::later",
            "run::memory",
            "structure::numbering",
        ],
    ),
    (
        "run::plan",
        &[
            "crate",
            "model",
            "model::cases",
            "numerics::timing",
            "results::combine",
            "run::memory",
            "run::options",
            "structure",
        ],
    ),
    (
        "run::replay",
        &[
            "cases",
            "crate",
            "geometry",
            "model",
            "numerics::resources",
            "numerics::timing",
            "prepare",
            "recovery",
            "results::later",
            "results::types",
            "run",
            "run::options",
            "run::plan",
            "run::setup",
        ],
    ),
    (
        "run::setup",
        &[
            "cases::stiffness",
            "crate",
            "elements",
            "loads::frames",
            "model",
            "model::cases",
            "model::loads",
            "numerics::timing",
            "results::combine",
            "results::later",
            "run::options",
            "structure",
            "structure::build",
        ],
    ),
    ("run::tests", &["run"]),
    (
        "structure",
        &[
            "constraints::diaphragm",
            "constraints::followers",
            "constraints::rigid",
            "elements::link",
            "geometry",
            "model",
            "model::cases",
            "numerics::resources",
            "structure::floors",
            "structure::frame_el",
            "structure::hidden",
            "structure::numbering",
            "structure::restraints",
            "structure::shell_el",
            "structure::springs",
        ],
    ),
    (
        "structure::blocks",
        &[
            "constraints::rigid",
            "geometry",
            "numerics::resources",
            "numerics::sparse",
            "structure::element",
            "structure::numbering",
        ],
    ),
    (
        "structure::build",
        &[
            "constraints::diaphragm",
            "constraints::followers",
            "constraints::rigid",
            "crate",
            "elements::link",
            "geometry",
            "loads",
            "loads::rhs",
            "loads::user_wind",
            "model",
            "model::cases",
            "model::joints",
            "numerics::eigen",
            "numerics::resources",
            "numerics::timing",
            "run::options",
            "structure",
            "structure::blocks",
            "structure::element",
            "structure::floors",
            "structure::frame_el",
            "structure::hidden",
            "structure::links",
            "structure::mass",
            "structure::numbering",
            "structure::plating",
            "structure::restraints",
            "structure::shell_el",
            "structure::springs",
        ],
    ),
    (
        "structure::element",
        &[
            "elements",
            "elements::frame",
            "elements::link",
            "geometry",
            "model",
            "numerics::timing (tests)",
            "structure",
            "structure::frame_el",
            "structure::hidden",
            "structure::shell_el",
            "structure::springs",
        ],
    ),
    (
        "structure::floors",
        &[
            "constraints::diaphragm",
            "geometry::area",
            "model",
            "structure::shell_el",
        ],
    ),
    (
        "structure::frame_el",
        &[
            "elements",
            "elements::frame",
            "geometry",
            "geometry::arms",
            "geometry::axes",
            "model",
            "model::frames",
        ],
    ),
    (
        "structure::hidden",
        &[
            "elements::edge",
            "elements::wall_joint",
            "geometry::axes",
            "model",
            "model::areas",
            "structure::frame_el",
            "structure::shell_el",
        ],
    ),
    (
        "structure::links",
        &["elements::link", "geometry::axes", "model", "model::links"],
    ),
    (
        "structure::mass",
        &[
            "constraints::diaphragm",
            "elements",
            "geometry",
            "geometry::axes",
            "model",
            "model::cases",
            "model::joints",
            "model::loads",
            "numerics::eigen",
        ],
    ),
    (
        "structure::numbering",
        &[
            "constraints::rigid",
            "geometry",
            "model",
            "numerics::resources",
            "numerics::sparse",
            "numerics::timing",
            "run::options",
            "structure::blocks",
        ],
    ),
    (
        "structure::plating",
        &[
            "constraints::rigid",
            "elements::edge",
            "geometry",
            "numerics::sparse",
            "structure::blocks",
            "structure::numbering",
            "structure::shell_el",
        ],
    ),
    (
        "structure::restraints",
        &[
            "constraints::rigid",
            "crate",
            "geometry",
            "model",
            "model::joints",
            "numerics::timing",
            "structure::blocks",
            "structure::element",
        ],
    ),
    (
        "structure::shell_el",
        &[
            "elements::edge (tests)",
            "elements::shell",
            "geometry",
            "geometry::area",
            "geometry::arms",
            "geometry::axes",
            "model",
            "model::areas",
        ],
    ),
    (
        "structure::springs",
        &[
            "geometry",
            "geometry::axes",
            "model",
            "model::joints",
            "structure::frame_el",
            "structure::shell_el",
        ],
    ),
];

/// Production dependencies between the solver's layers. The crate root and API facades have their own
/// exact rows above.
const LAYER_IMPORTS: &[(&str, &[&str])] = &[
    ("numerics", &[]),
    ("geometry", &[]),
    ("model", &["geometry"]),
    ("elements", &["geometry", "numerics"]),
    ("constraints", &["model", "geometry", "numerics"]),
    ("check", &["model", "geometry", "constraints"]),
    ("prepare", &["model", "geometry", "constraints", "check"]),
    (
        "structure",
        &["model", "geometry", "numerics", "constraints", "elements"],
    ),
    (
        "loads",
        &[
            "model",
            "geometry",
            "numerics",
            "constraints",
            "elements",
            "structure",
            "results",
        ],
    ),
    (
        "cases",
        &[
            "model",
            "geometry",
            "numerics",
            "constraints",
            "elements",
            "structure",
            "loads",
            "recovery",
            "results",
            "check",
        ],
    ),
    (
        "recovery",
        &[
            "model",
            "geometry",
            "numerics",
            "constraints",
            "elements",
            "structure",
            "loads",
            "results",
            "prepare",
        ],
    ),
    ("results", &["model", "geometry", "numerics"]),
    (
        "run",
        &[
            "model",
            "geometry",
            "numerics",
            "constraints",
            "elements",
            "structure",
            "loads",
            "cases",
            "recovery",
            "results",
            "prepare",
            "check",
        ],
    ),
];

/// Existing imports outside the production layer rules, with the item or operation that needs each edge.
const EXCEPTIONS: &[(&str, &str, &str)] = &[
    (
        "cases::linear",
        "run::memory",
        "The case batch size comes from the memory plan.",
    ),
    (
        "cases::reanalysis",
        "prepare",
        "Repeated solves share the ordinary model preparation.",
    ),
    (
        "cases::reanalysis",
        "run",
        "Repeated solves share the ordinary case order and linear run.",
    ),
    (
        "cases::reanalysis",
        "run::options",
        "Each solve uses the caller's run options.",
    ),
    (
        "cases::reanalysis",
        "run::setup",
        "Repeated solves reuse parts of the ordinary run setup.",
    ),
    (
        "check::spectrum",
        "loads::seismic::kds",
        "The input check uses the same site and zone tables as load generation.",
    ),
    (
        "constraints::diaphragm",
        "results::types",
        "The diaphragm centres are returned in their public result record.",
    ),
    (
        "constraints::followers",
        "structure::shell_el",
        "Membrane followers use the shell nodes and geometry from setup.",
    ),
    (
        "constraints::links",
        "elements::link",
        "Fixed link directions use the link's deformation map.",
    ),
    (
        "elements",
        "model::frames",
        "Frame properties carry the frame kind.",
    ),
    (
        "elements::edge",
        "model::frames",
        "The edge-tie formulation supplies the frame kind to its member formulation.",
    ),
    (
        "elements::frame",
        "model::frames",
        "The frame kind selects the bending and geometric stiffness laws.",
    ),
    (
        "elements::shell",
        "model::areas",
        "The shell type selects the membrane or plate formulation.",
    ),
    (
        "prepare::frame_props",
        "elements::profile",
        "Section preparation supplies the nonprismatic segment profiles.",
    ),
    (
        "prepare::frame_props",
        "elements::shell",
        "Material preparation supplies the shell's numerical material record.",
    ),
    (
        "prepare::patterns",
        "loads::wind::areas",
        "Pattern expansion uses the existing wind area and frame load operations.",
    ),
    (
        "results::combine",
        "elements",
        "Result combinations align stations using each frame's properties.",
    ),
    (
        "results::combine",
        "elements::frame",
        "An envelope holds the frame's hinge record.",
    ),
    (
        "results::combine",
        "recovery::stories",
        "Combining joint drifts uses the same governing story drift calculation.",
    ),
    (
        "results::combine",
        "run::memory",
        "The run sets the allowance and options for the combination part store.",
    ),
    (
        "results::later",
        "run::options",
        "The legacy result-kind setters point to the run's result selection.",
    ),
    (
        "results::parts",
        "run::memory",
        "Spill files use the run's configured directory and part sizes.",
    ),
    (
        "results::types",
        "constraints::diaphragm",
        "Case and mode records carry diaphragm motion and acceleration.",
    ),
    (
        "results::types",
        "elements",
        "Frame results work out forces at a station from the stored member loads.",
    ),
    (
        "results::types",
        "elements::frame",
        "Frame results carry the hinges needed to recover forces and displacements.",
    ),
    (
        "structure::build",
        "loads",
        "Automatic restraints check which nearly free directions carry a load.",
    ),
    (
        "structure::build",
        "loads::rhs",
        "That restraint check uses the run's carried forces.",
    ),
    (
        "structure::build",
        "loads::user_wind",
        "Setup reports wind rows whose diaphragm has no joints at the story.",
    ),
    (
        "structure::build",
        "run::options",
        "Setup takes the run's numerical resources and order options.",
    ),
    (
        "structure::numbering",
        "run::options",
        "Numbering uses the run's ordering settings and cache.",
    ),
];

fn normal_layer_import(source: &str, target: &str) -> bool {
    fn layer(module: &str) -> &str {
        module.split_once("::").map_or(module, |(first, _)| first)
    }
    let source = layer(source);
    let target_layer = layer(target);
    target.ends_with(" (tests)")
        || target == "crate"
        || source == target_layer
        // A module with no row in LAYER_IMPORTS (the crate root and the public modules above the layers:
        // `api`, `bench` and facades such as `cracked` or `piers`) is free of the layer rule on purpose; its
        // exact row in ALLOWED still holds it.
        || LAYER_IMPORTS
            .iter()
            .find(|(name, _)| *name == source)
            .is_none_or(|(_, imports)| imports.contains(&target_layer))
}

#[test]
fn imports_follow_the_layers() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = BTreeMap::new();
    read_dir(&src, &src, &mut files);
    assert!(files.len() > 30, "solver/src read: {} files", files.len());
    let found = imports(&files);

    let allowed: BTreeMap<&str, BTreeSet<&str>> = ALLOWED
        .iter()
        .map(|(m, row)| (*m, row.iter().copied().collect()))
        .collect();
    let mut problems = Vec::new();
    let mut rows = Vec::new();
    for (module, imports) in &found {
        let row = allowed.get(module.as_str());
        let mut wrong = false;
        match row {
            None => {
                problems.push(format!("{module}: no row in ALLOWED"));
                wrong = true;
            }
            Some(row) => {
                for i in imports {
                    if !row.contains(i.as_str()) {
                        problems.push(format!("{module}: imports {i}, which is not on its row"));
                        wrong = true;
                    }
                    if !normal_layer_import(module, i)
                        && !EXCEPTIONS.iter().any(|(source, target, _)| {
                            *source == module.as_str() && *target == i.as_str()
                        })
                    {
                        problems.push(format!("{module}: imports {i} without a layer exception"));
                        wrong = true;
                    }
                }
                for i in row {
                    if !imports.contains(*i) {
                        problems.push(format!(
                            "{module}: its row names {i}, which it no longer imports (delete the entry)"
                        ));
                        wrong = true;
                    }
                }
            }
        }
        if wrong {
            rows.push(row_text(module, imports));
        }
    }
    for module in allowed.keys() {
        if !found.contains_key(*module) {
            problems.push(format!(
                "{module}: a row, but no such file under solver/src"
            ));
        }
    }
    for &(source, target, reason) in EXCEPTIONS {
        if reason.trim().is_empty() {
            problems.push(format!(
                "{source}: no reason for the exception for {target}"
            ));
        }
        if normal_layer_import(source, target)
            || !found
                .get(source)
                .is_some_and(|imports| imports.contains(target))
        {
            problems.push(format!(
                "{source}: unnecessary layer exception for {target}"
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "the layers of solver/src changed:\n  {}\n\nwhat those modules import today:\n{}",
        problems.join("\n  "),
        rows.join("\n")
    );
}

/// The reader on a small made-up crate: every form of import it must see, and what it must not.
#[test]
fn the_reader_sees_every_form_of_import() {
    let files: BTreeMap<Vec<String>, String> = [
        (
            "",
            "pub mod a; pub mod b; pub mod c;\n\
             pub use a::{run, Thing as Renamed};\n\
             pub use c::inner;\n\
             pub struct Error;",
        ),
        (
            "a",
            "use crate::b::{self, x::{Y, Z}};\n\
             // use crate::c::Nope; a comment is not read\n\
             /// see [`crate::c::Doc`]\n\
             pub fn run() { let s = \"crate::c::in_a_string\"; crate::inner::go(); let c = '{'; }\n\
             pub struct Thing;\n\
             mod dense { fn f() { super::run(); } }\n\
             #[cfg(test)]\nmod tests { use super::*; use crate::Error; fn t() { crate::Renamed; } }",
        ),
        (
            "b",
            "pub mod x; use super::Error; use crate::c; fn g<'a>(s: &'a str) { c::inner::go(); }",
        ),
        ("b::x", "use super::super::a::run; pub struct Y; pub struct Z;"),
        ("c", "pub mod inner;"),
        ("c::inner", "pub fn go() { std::process::id(); }"),
    ]
    .into_iter()
    .map(|(m, text)| (segments(m), text.to_string()))
    .collect();
    let found = imports(&files);
    let set = |list: &[&str]| -> BTreeSet<String> { list.iter().map(|s| s.to_string()).collect() };
    assert_eq!(found["crate"], set(&["a", "c::inner"]));
    assert_eq!(found["a"], set(&["b", "b::x", "c::inner", "crate (tests)"]));
    assert_eq!(found["b"], set(&["c", "c::inner", "crate"]));
    assert_eq!(found["b::x"], set(&["a"]));
    assert_eq!(found["c"], set(&[]));
    assert_eq!(found["c::inner"], set(&[]));
}

fn segments(module: &str) -> Vec<String> {
    if module.is_empty() || module == "crate" {
        Vec::new()
    } else {
        module.split("::").map(String::from).collect()
    }
}

fn name(module: &[String]) -> String {
    if module.is_empty() {
        "crate".to_string()
    } else {
        module.join("::")
    }
}

fn row_text(module: &str, imports: &BTreeSet<String>) -> String {
    let list: Vec<String> = imports.iter().map(|i| format!("\"{i}\"")).collect();
    format!("    (\"{module}\", &[{}]),", list.join(", "))
}

fn read_dir(root: &Path, dir: &Path, files: &mut BTreeMap<Vec<String>, String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            read_dir(root, &path, files);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let rel = path.strip_prefix(root).unwrap().with_extension("");
            let mut module: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            if module == ["lib"] || module.last().is_some_and(|l| l == "mod") {
                module.pop();
            }
            files.insert(module, std::fs::read_to_string(&path).unwrap());
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    /// `::`
    Sep,
    Punct(char),
}

/// The source with comments, strings and character literals made blank (line breaks kept).
fn strip(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < c.len() {
        let blank = |out: &mut String, ch: char| out.push(if ch == '\n' { '\n' } else { ' ' });
        if c[i] == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
                out.push(' ');
            }
        } else if c[i] == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            loop {
                if i >= c.len() {
                    break;
                }
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
        } else if let Some(open) = raw_string(&c, i) {
            // A raw string: r"…", r#"…"#, br#"…"#.
            let hashes = open - i - if c[i] == 'b' { 2 } else { 1 };
            let mut j = open + 1;
            while j < c.len() {
                if c[j] == '"' && (0..hashes).all(|h| c.get(j + 1 + h) == Some(&'#')) {
                    j += 1 + hashes;
                    break;
                }
                j += 1;
            }
            for &ch in &c[i..j.min(c.len())] {
                blank(&mut out, ch);
            }
            i = j;
        } else if c[i] == '"' {
            let mut j = i + 1;
            while j < c.len() && c[j] != '"' {
                if c[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            for &ch in &c[i..(j + 1).min(c.len())] {
                blank(&mut out, ch);
            }
            i = j + 1;
        } else if c[i] == '\'' && (c.get(i + 1) == Some(&'\\') || c.get(i + 2) == Some(&'\'')) {
            // A character literal ('x', '\n', '\u{7f}'); a lifetime ('a) is left as it is.
            let mut j = i + 1;
            if c[j] == '\\' {
                j += 2;
            } else {
                j += 1;
            }
            while j < c.len() && c[j] != '\'' {
                j += 1;
            }
            for _ in i..=j.min(c.len() - 1) {
                out.push(' ');
            }
            i = j + 1;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Where the opening quote of a raw string starting at `c[i]` is, if one starts there.
fn raw_string(c: &[char], i: usize) -> Option<usize> {
    let word_start = i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_');
    let mut j = match (c[i], c.get(i + 1)) {
        ('r', _) => i + 1,
        ('b', Some('r')) => i + 2,
        _ => return None,
    };
    while c.get(j) == Some(&'#') {
        j += 1;
    }
    (word_start && c.get(j) == Some(&'"')).then_some(j)
}

fn tokens(code: &str) -> Vec<Tok> {
    let c: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_alphabetic() || ch == '_' || ch.is_ascii_digit() {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(c[start..i].iter().collect()));
        } else if ch == ':' && c.get(i + 1) == Some(&':') {
            out.push(Tok::Sep);
            i += 2;
        } else {
            if !ch.is_whitespace() {
                out.push(Tok::Punct(ch));
            }
            i += 1;
        }
    }
    out
}

fn ident(t: Option<&Tok>) -> Option<&str> {
    match t {
        Some(Tok::Ident(s)) => Some(s),
        _ => None,
    }
}

/// One path of a `use` tree: its segments and the name it brings in (`None` for a glob).
struct Leaf {
    path: Vec<String>,
    name: Option<String>,
}

/// Reads a `use` tree from `t[*i]` to its `;`.
fn use_tree(t: &[Tok], i: &mut usize, prefix: Vec<String>, out: &mut Vec<Leaf>) {
    let mut path = prefix;
    loop {
        match t.get(*i) {
            Some(Tok::Punct('{')) => {
                *i += 1;
                while *i < t.len() && t[*i] != Tok::Punct('}') {
                    use_tree(t, i, path.clone(), out);
                    if t.get(*i) == Some(&Tok::Punct(',')) {
                        *i += 1;
                    }
                }
                *i += 1;
                return;
            }
            Some(Tok::Punct('*')) => {
                *i += 1;
                out.push(Leaf { path, name: None });
                return;
            }
            Some(Tok::Sep) => *i += 1,
            Some(Tok::Ident(s)) => {
                path.push(s.clone());
                *i += 1;
                if t.get(*i) == Some(&Tok::Sep) {
                    *i += 1;
                    continue;
                }
                if path.last().is_some_and(|l| l == "self") {
                    path.pop();
                }
                let mut name = path.last().cloned();
                if ident(t.get(*i)) == Some("as") {
                    name = ident(t.get(*i + 1)).map(String::from);
                    *i += 2;
                }
                out.push(Leaf { path, name });
                return;
            }
            _ => return,
        }
    }
}

/// Where a path written in `module` (inside `inline` modules written in the file) starts, from the root.
fn absolute(
    path: &[String],
    module: &[String],
    inline: usize,
    modules: &BTreeSet<Vec<String>>,
) -> Option<Vec<String>> {
    let first = path.first()?;
    let mut base;
    let rest;
    if first == "crate" {
        base = Vec::new();
        rest = &path[1..];
    } else if first == "self" {
        base = module.to_vec();
        rest = &path[1..];
    } else if first == "super" {
        let ups = path.iter().take_while(|s| *s == "super").count();
        base = module.to_vec();
        for _ in 0..ups.saturating_sub(inline) {
            base.pop()?;
        }
        rest = &path[ups..];
    } else {
        let mut child = module.to_vec();
        child.push(first.clone());
        if !modules.contains(&child) {
            return None; // another crate, or an item of this module
        }
        base = module.to_vec();
        rest = path;
    }
    base.extend(rest.iter().cloned());
    Some(base)
}

type Aliases = BTreeMap<(Vec<String>, String), Vec<String>>;

/// The module that holds what an absolute path names, following re-exports.
fn holder(
    path: &[String],
    modules: &BTreeSet<Vec<String>>,
    aliases: &Aliases,
    depth: usize,
) -> Vec<String> {
    let mut cur: Vec<String> = Vec::new();
    for (k, seg) in path.iter().enumerate() {
        let mut next = cur.clone();
        next.push(seg.clone());
        if modules.contains(&next) {
            cur = next;
            continue;
        }
        if depth < 8 {
            if let Some(target) = aliases.get(&(cur.clone(), seg.clone())) {
                let mut p = target.clone();
                p.extend(path[k + 1..].iter().cloned());
                return holder(&p, modules, aliases, depth + 1);
            }
        }
        break;
    }
    cur
}

/// The module an absolute path names, when it names a whole module (following re-exports).
fn module_named(
    path: &[String],
    modules: &BTreeSet<Vec<String>>,
    aliases: &Aliases,
    depth: usize,
) -> Option<Vec<String>> {
    let mut cur: Vec<String> = Vec::new();
    for (k, seg) in path.iter().enumerate() {
        let mut next = cur.clone();
        next.push(seg.clone());
        if modules.contains(&next) {
            cur = next;
            continue;
        }
        let target = aliases
            .get(&(cur.clone(), seg.clone()))
            .filter(|_| depth < 8)?;
        let mut p = target.clone();
        p.extend(path[k + 1..].iter().cloned());
        return module_named(&p, modules, aliases, depth + 1);
    }
    Some(cur)
}

/// What each module imports from the others (names as in [`ALLOWED`]).
fn imports(files: &BTreeMap<Vec<String>, String>) -> BTreeMap<String, BTreeSet<String>> {
    let modules: BTreeSet<Vec<String>> = files.keys().cloned().collect();
    let toks: BTreeMap<&Vec<String>, Vec<Tok>> = files
        .iter()
        .map(|(m, text)| (m, tokens(&strip(text))))
        .collect();

    // The names each module re-exports by `pub use`.
    let mut aliases = Aliases::new();
    for (module, t) in &toks {
        for i in 0..t.len() {
            if ident(t.get(i)) != Some("use") || !is_pub_use(t, i) {
                continue;
            }
            let mut j = i + 1;
            let mut leaves = Vec::new();
            use_tree(t, &mut j, Vec::new(), &mut leaves);
            for leaf in leaves {
                let (Some(name), Some(abs)) =
                    (leaf.name, absolute(&leaf.path, module, 0, &modules))
                else {
                    continue;
                };
                aliases.insert(((*module).clone(), name), abs);
            }
        }
    }

    let mut found = BTreeMap::new();
    for (module, t) in &toks {
        let mut plain = BTreeSet::new();
        let mut tests = BTreeSet::new();
        let mut record = |path: &[String], inline: usize, in_test: bool| {
            let Some(abs) = absolute(path, module, inline, &modules) else {
                return;
            };
            let target = holder(&abs, &modules, &aliases, 0);
            if &target != *module {
                if in_test { &mut tests } else { &mut plain }.insert(name(&target));
            }
        };
        // Module names this file brought in by `use` (`use crate::elements;`), and the modules they name.
        let mut local: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // Open blocks: (depth at which each closes, a module written inline, under `#[cfg(test)]`).
        let mut scopes: Vec<(usize, bool, bool)> = Vec::new();
        let mut depth = 0;
        let mut pending_test = false;
        let mut i = 0;
        while i < t.len() {
            let in_test = pending_test || scopes.iter().any(|s| s.2);
            let inline = scopes.iter().filter(|s| s.1).count();
            match &t[i] {
                Tok::Punct('#') => {
                    // An attribute: `#[…]` or `#![…]`.
                    let mut j = i + 1;
                    if t.get(j) == Some(&Tok::Punct('!')) {
                        j += 1;
                    }
                    if t.get(j) == Some(&Tok::Punct('[')) {
                        let mut level = 0;
                        let mut words = Vec::new();
                        while j < t.len() {
                            match &t[j] {
                                Tok::Punct('[') => level += 1,
                                Tok::Punct(']') => {
                                    level -= 1;
                                    if level == 0 {
                                        break;
                                    }
                                }
                                Tok::Ident(s) => words.push(s.as_str()),
                                _ => {}
                            }
                            j += 1;
                        }
                        if words.contains(&"cfg")
                            && words.contains(&"test")
                            && !words.contains(&"not")
                        {
                            pending_test = true;
                        }
                        i = j + 1;
                        continue;
                    }
                }
                Tok::Punct('{') => {
                    depth += 1;
                    let is_mod = i >= 2 && ident(t.get(i - 2)) == Some("mod");
                    if is_mod || pending_test {
                        scopes.push((depth, is_mod, pending_test));
                    }
                    pending_test = false;
                }
                Tok::Punct('}') => {
                    while scopes.last().is_some_and(|s| s.0 == depth) {
                        scopes.pop();
                    }
                    depth -= 1;
                }
                Tok::Punct(';') => pending_test = false,
                Tok::Ident(s)
                    if s == "use" && i.checked_sub(1).map(|p| &t[p]) != Some(&Tok::Sep) =>
                {
                    let mut j = i + 1;
                    let mut leaves = Vec::new();
                    use_tree(&t[..], &mut j, Vec::new(), &mut leaves);
                    for leaf in &leaves {
                        record(&leaf.path, inline, in_test);
                        let abs = absolute(&leaf.path, module, inline, &modules);
                        if let (Some(name), Some(abs)) = (&leaf.name, abs) {
                            if let Some(m) = module_named(&abs, &modules, &aliases, 0) {
                                local.insert(name.clone(), m);
                            }
                        }
                    }
                    i = j;
                    continue;
                }
                Tok::Ident(s)
                    if t.get(i + 1) == Some(&Tok::Sep)
                        && i.checked_sub(1).map(|p| &t[p]) != Some(&Tok::Sep)
                        && i.checked_sub(1).map(|p| &t[p]) != Some(&Tok::Punct('$')) =>
                {
                    let mut child = (*module).clone();
                    child.push(s.clone());
                    let start = if ["crate", "super", "self"].contains(&s.as_str())
                        || modules.contains(&child)
                    {
                        Some(vec![s.clone()])
                    } else {
                        // Through a module name brought in by `use`: from the root.
                        local.get(s).map(|m| {
                            let mut p = vec!["crate".to_string()];
                            p.extend(m.iter().cloned());
                            p
                        })
                    };
                    if let Some(mut path) = start {
                        let mut j = i + 1;
                        while t.get(j) == Some(&Tok::Sep) {
                            match ident(t.get(j + 1)) {
                                Some(seg) => path.push(seg.to_string()),
                                None => break,
                            }
                            j += 2;
                        }
                        record(&path, inline, in_test);
                        i = j;
                        continue;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let mut all = plain.clone();
        for t in tests.difference(&plain) {
            all.insert(format!("{t} (tests)"));
        }
        found.insert(name(module), all);
    }
    found
}

/// `pub use` or `pub(crate) use` (a re-export others may name a path through).
fn is_pub_use(t: &[Tok], i: usize) -> bool {
    match i.checked_sub(1).map(|p| &t[p]) {
        Some(Tok::Ident(p)) => p == "pub",
        Some(Tok::Punct(')')) => {
            let mut j = i - 1;
            while j > 0 && t[j] != Tok::Punct('(') {
                j -= 1;
            }
            j > 0 && ident(t.get(j - 1)) == Some("pub")
        }
        _ => false,
    }
}
