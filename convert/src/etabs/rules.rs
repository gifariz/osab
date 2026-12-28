//! The ETABS text rules: sections, keywords and keys with their status.
//! Add a rule here, its handler in `import.rs` (or the module it names) and `export.rs`, and its
//! fixture folder `tests/fixtures/rules/<id>/`. `later` rules name the converter task that will map them;
//! value spellings marked *(check)* in the plan are listed as the plan gives them until a fixture of the
//! format settles them.

use crate::rules::{
    Arity::*, KeyRule as K, KeywordRule, Positional, SectionRule, Status, ValueRule as V,
};
use crate::units::Dim as D;

const DESIGN_ONLY: &str = "design settings: no effect on analysis results";
const SPECIFIED_WALL_LAYOUT: &str =
    "specified wall rebar layout and confinement are not converted: wall reinforcement left out";
const YES_NO: &[V] = &[V::map("Yes"), V::map("No")];
const NONLINEAR_SOLUTION: &str = "nonlinear solution controls: not used";
const DESIGN_PROPERTY: &str =
    "a design property of the section: the analysis uses A, I, J and shear areas";
pub(super) const OTHER_FUNCTION: &str =
    "a time history, power spectral density or steady state function: no case OSAB analyses uses one";
const NOTES: &str = "a note for the user";
const SEGMENTS: &str =
    "pieces of a frame between its joints: no effect on a linear frame (OSAB splits frames at joints and crossings)";

const fn number(key: &'static str, id: &'static str, dim: D) -> K {
    K::map(key, id, One, Some(dim))
}

const fn text(key: &'static str, id: &'static str) -> K {
    K::map(key, id, One, None)
}

/// How a segment's bending stiffness varies (`VARI3`, `VARI2`).
const VARIATIONS: &[V] = &[V::map("LINEAR"), V::map("PARABOLIC"), V::map("CUBIC")];

const fn sec(name: &'static str, id: &'static str, status: Status) -> SectionRule {
    SectionRule { name, id, status }
}

const fn kw(
    section: &'static str,
    keyword: &'static str,
    id: &'static str,
    positional: Positional,
    keys: &'static [K],
) -> KeywordRule {
    KeywordRule {
        section,
        keyword,
        id,
        positional,
        status: Status::Map,
        keys,
    }
}

/// Every section the converter knows, in the format's own order (the importer reads
/// them in this order, whatever the file's). `Map` sections have keyword rules below (a keyword without one
/// is an unknown); the others are taken as a whole.
pub static SECTIONS: &[SectionRule] = &[
    sec("PROGRAM INFORMATION", "etabs.program", Status::Map),
    sec("CONTROLS", "etabs.controls", Status::Map),
    sec(
        "STORIES - IN SEQUENCE FROM TOP",
        "etabs.stories",
        Status::Map,
    ),
    sec("GRIDS", "etabs.grids", Status::Map),
    sec("DIAPHRAGM NAMES", "etabs.diaphragms", Status::Map),
    sec("MATERIAL PROPERTIES", "etabs.materials", Status::Map),
    sec(
        "REBAR DEFINITIONS",
        "etabs.rebar",
        Status::Ignore("bar sizes: read for cracked cases (the slab design preferences' bar size)"),
    ),
    sec("FRAME SECTIONS", "etabs.frame-sections", Status::Map),
    sec(
        "NONPRISMATIC SECTIONS",
        "etabs.nonprismatic-sections",
        Status::Map,
    ),
    sec("CONCRETE SECTIONS", "etabs.concrete-sections", Status::Map),
    sec(
        "TENDON SECTIONS",
        "etabs.tendon-sections",
        Status::Ignore("tendon definitions: no effect while no tendon uses them"),
    ),
    sec("SLAB PROPERTIES", "etabs.slab-props", Status::Map),
    sec("DECK PROPERTIES", "etabs.deck-props", Status::Map),
    sec("WALL PROPERTIES", "etabs.wall-props", Status::Map),
    sec("LINK PROPERTIES", "etabs.link-props", Status::Map),
    sec("FRAME HINGE PROPERTIES", "etabs.hinge-props", Status::Map),
    sec(
        "PANEL ZONE PROPERTIES",
        "etabs.panel-zones",
        Status::Ignore("panel zone definitions: no effect while no joint uses them"),
    ),
    sec(
        "LINE GAUGE PROPERTIES",
        "etabs.line-gauge-props",
        Status::Map,
    ),
    sec(
        "AREA GAUGE PROPERTIES",
        "etabs.area-gauge-props",
        Status::Map,
    ),
    sec(
        "PIER/SPANDREL NAMES",
        "etabs.pier-spandrel-names",
        Status::Map,
    ),
    sec(
        "POINT SPRING PROPERTIES",
        "etabs.point-springs",
        Status::Map,
    ),
    sec("AREA SPRING PROPERTIES", "etabs.area-springs", Status::Map),
    sec("LINE SPRING PROPERTIES", "etabs.line-springs", Status::Map),
    sec("POINT COORDINATES", "etabs.points", Status::Map),
    sec("LINE CONNECTIVITIES", "etabs.lines", Status::Map),
    sec("AREA CONNECTIVITIES", "etabs.areas", Status::Map),
    sec("LINE GAUGE CONNECTIVITIES", "etabs.line-gauges", Status::Map),
    sec("AREA GAUGE CONNECTIVITIES", "etabs.area-gauges", Status::Map),
    // Link objects: `LINK "k" POINT1 "story" "p" POINT2 "story" "p"` (each link once, a story for each end) and
    // `LINKASSIGN "k" PROPERTY "p" [ANG a]`.
    sec("LINK CONNECTIVITIES", "etabs.links", Status::Map),
    sec("GROUPS", "etabs.groups", Status::Map),
    sec("POINT ASSIGNS", "etabs.point-assigns", Status::Map),
    sec("LINE ASSIGNS", "etabs.line-assigns", Status::Map),
    sec("AREA ASSIGNS", "etabs.area-assigns", Status::Map),
    sec(
        "LINE GAUGE ASSIGNS",
        "etabs.line-gauge-assigns",
        Status::Map,
    ),
    sec(
        "AREA GAUGE ASSIGNS",
        "etabs.area-gauge-assigns",
        Status::Map,
    ),
    sec("LINK ASSIGNS", "etabs.link-assigns", Status::Map),
    sec(
        "FRAME HINGE ASSIGNMENTS",
        "etabs.hinge-assigns",
        Status::Map,
    ),
    sec(
        "FRAME HINGE OVERWRITES",
        "etabs.hinge-overwrites",
        Status::Map,
    ),
    sec(
        "AREA HINGE ASSIGNMENTS",
        "etabs.area-hinge-assigns",
        Status::Map,
    ),
    sec("FUNCTIONS", "etabs.functions", Status::Map),
    sec("LOAD PATTERNS", "etabs.patterns", Status::Map),
    sec("POINT OBJECT LOADS", "etabs.point-loads", Status::Map),
    sec("FRAME OBJECT LOADS", "etabs.frame-loads", Status::Map),
    // The program writes the load sets before the shell loads that name them.
    sec("SHELL UNIFORM LOAD SETS", "etabs.load-sets", Status::Map),
    sec("SHELL OBJECT LOADS", "etabs.shell-loads", Status::Map),
    sec("ANALYSIS OPTIONS", "etabs.analysis-options", Status::Map),
    sec("MASS SOURCE", "etabs.mass-source", Status::Map),
    sec(
        "ANALYSIS MODEL INFORMATION",
        "etabs.analysis-model",
        Status::Map,
    ),
    sec("LOAD CASES", "etabs.cases", Status::Map),
    sec("LOAD COMBINATIONS", "etabs.combos", Status::Map),
    sec(
        "AUTO SELECT SECTION LISTS",
        "etabs.auto-select",
        Status::Ignore("lists of sections for design: a frame on a list is reported"),
    ),
    sec(
        "SECTION DESIGNER SECTIONS",
        "etabs.sd-sections",
        Status::Ignore("section designer shapes: a frame using one is reported"),
    ),
    sec(
        "AUTO CONSTRUCTION SEQUENCE CASE",
        "etabs.auto-construction",
        Status::Map,
    ),
    sec(
        "GENERALIZED DISPLACEMENTS",
        "etabs.generalized-displacements",
        Status::Ignore("output only"),
    ),
    sec(
        "SECTION CUTS",
        "etabs.section-cuts",
        Status::Ignore("output only"),
    ),
    sec(
        "STEEL DESIGN PREFERENCES",
        "etabs.design.steel",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "CONCRETE DESIGN PREFERENCES",
        "etabs.design.concrete",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "COMPOSITE DESIGN PREFERENCES",
        "etabs.design.composite",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "COMPOSITE COLUMN DESIGN PREFERENCES",
        "etabs.design.composite-column",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "WALL DESIGN PREFERENCES",
        "etabs.design.wall",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "CONCRETE SLAB DESIGN PREFERENCES",
        "etabs.design.slab",
        Status::Ignore(
            "design settings; for cracked cases the covers, bar size and inner layer of the slab design code are read",
        ),
    ),
    sec(
        "CONCRETE SHELL DESIGN PREFERENCES",
        "etabs.design.shell",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "STEEL DESIGN OVERWRITES",
        "etabs.design.steel-overwrites",
        Status::Ignore(DESIGN_ONLY),
    ),
    sec(
        "TABLE SETS",
        "etabs.table-sets",
        Status::Ignore("display only"),
    ),
    sec(
        "DIMENSION LINES",
        "etabs.dimension-lines",
        Status::Ignore("drawing only"),
    ),
    sec(
        "DEVELOPED ELEVATIONS",
        "etabs.developed-elevations",
        Status::Ignore("drawing only"),
    ),
    sec(
        "PROJECT INFORMATION",
        "etabs.project-info",
        Status::Ignore("project information only"),
    ),
    sec(
        "LOG",
        "etabs.log",
        Status::Ignore("the file's log (free text)"),
    ),
    sec(
        "END OF MODEL FILE",
        "etabs.end",
        Status::Ignore("end of the file"),
    ),
];

const FRAME_MODIFIERS: [K; 8] = [
    number("AMOD", "frame-section.modifiers", D::None),
    number("A2MOD", "frame-section.modifiers", D::None),
    number("A3MOD", "frame-section.modifiers", D::None),
    number("JMOD", "frame-section.modifiers", D::None),
    number("I2MOD", "frame-section.modifiers", D::None),
    number("I3MOD", "frame-section.modifiers", D::None),
    number("MMOD", "frame-section.modifiers", D::None),
    number("WMOD", "frame-section.modifiers", D::None),
];

/// Modifier keys of shell properties, in OSAB's order (f11 f22 f12 m11 m22 m12 v13 v23 mass weight).
pub const SHELL_MODIFIER_KEYS: [&str; 10] = [
    "F11MOD", "F22MOD", "F12MOD", "M11MOD", "M22MOD", "M12MOD", "V13MOD", "V23MOD", "MMOD", "WMOD",
];

/// Frame object modifier keys, in OSAB's order (A As2 As3 J I22 I33 mass weight).
pub const LINE_MODIFIER_KEYS: [&str; 8] = [
    "PROPMODA",
    "PROPMODA2",
    "PROPMODA3",
    "PROPMODT",
    "PROPMODI22",
    "PROPMODI33",
    "PROPMODM",
    "PROPMODW",
];

/// Area object modifier keys, in OSAB's order.
pub const AREA_MODIFIER_KEYS: [&str; 10] = [
    "PROPMODF11",
    "PROPMODF22",
    "PROPMODF12",
    "PROPMODM11",
    "PROPMODM22",
    "PROPMODM12",
    "PROPMODV13",
    "PROPMODV23",
    "PROPMODM",
    "PROPMODW",
];

const SHELL_MODIFIERS: [K; 10] = [
    number("F11MOD", "shell-prop.modifiers", D::None),
    number("F22MOD", "shell-prop.modifiers", D::None),
    number("F12MOD", "shell-prop.modifiers", D::None),
    number("M11MOD", "shell-prop.modifiers", D::None),
    number("M22MOD", "shell-prop.modifiers", D::None),
    number("M12MOD", "shell-prop.modifiers", D::None),
    number("V13MOD", "shell-prop.modifiers", D::None),
    number("V23MOD", "shell-prop.modifiers", D::None),
    number("MMOD", "shell-prop.modifiers", D::None),
    number("WMOD", "shell-prop.modifiers", D::None),
];

const MODELING_TYPES: &[V] = &[
    V::map("ShellThin"),
    V::map("ShellThick"),
    V::map("Membrane"),
    V::drop(
        "Layered",
        "shell-prop.layered",
        "layered shells are not analysed: the areas using it are left out",
    ),
];

const PARTIAL_FIXITY: &str = "partly fixed frame ends are not done: the end stays released";

const TEMPERATURE: &str = "temperature loads are not analysed: the load is left out";

const LOAD_DIRS: &[V] = &[
    V::map("GRAV"),
    V::map("X"),
    V::map("Y"),
    // The format has no Z word: "Z" reads as no direction (written back as " "), and a global Z load is
    // written as GRAV with the value negated.
    V::drop(
        "Z",
        "load.dir.z",
        "not a direction word of the text model (it reads as no direction): the load is left out",
    ),
    // What the program writes for a load whose direction it did not read (`DIR " "`).
    V::drop(
        " ",
        "load.dir.none",
        "no direction (the program that wrote the file read none): the load is left out",
    ),
    V::drop(
        "",
        "load.dir.none",
        "no direction (the program that wrote the file read none): the load is left out",
    ),
    // Local axes of the frame or area.
    V::map("1"),
    V::map("2"),
    V::map("3"),
    // Per length (area) of the object's projection on a plane at right angles to the global direction
    // (spellings not yet checked on a written file).
    V::map("XPROJ"),
    V::map("YPROJ"),
    V::map("GRAVPROJ"),
];

const MOMENT_LOAD: &str =
    "distributed and point moments on frames are not analysed: the load is left out";

/// Keyword rules, by section.
pub static KEYWORDS: &[KeywordRule] = &[
    kw(
        "PROGRAM INFORMATION",
        "PROGRAM",
        "program.program",
        Positional::Free,
        &[text("VERSION", "program.version")],
    ),
    kw(
        "CONTROLS",
        "UNITS",
        "controls.units",
        Positional::Free,
        &[],
    ),
    kw(
        "CONTROLS",
        "TITLE1",
        "controls.title",
        Positional::Free,
        &[],
    ),
    kw(
        "CONTROLS",
        "TITLE2",
        "controls.title",
        Positional::Free,
        &[],
    ),
    kw(
        "CONTROLS",
        "PREFERENCE",
        "controls.preference",
        Positional::Free,
        &[number("MERGETOL", "controls.mergetol", D::Length)],
    ),
    KeywordRule {
        section: "CONTROLS",
        keyword: "RLLF",
        id: "controls.rllf",
        positional: Positional::Free,
        status: Status::Ignore("live load reduction acts on design forces only"),
        keys: &[],
    },
    kw(
        "STORIES - IN SEQUENCE FROM TOP",
        "STORY",
        "story",
        Positional::Free,
        &[
            number("HEIGHT", "story.height", D::Length),
            number("ELEV", "story.elev", D::Length),
            K::ignore("MASTERSTORY", "story.master", One, "editing aid"),
            K::ignore("SIMILARTO", "story.similar", One, "editing aid"),
        ],
    ),
    kw(
        "GRIDS",
        "GRIDSYSTEM",
        "grid-system",
        Positional::Free,
        &[
            text("TYPE", "grid-system.type").with(&[
                V::map("CARTESIAN"),
                V::ignore(
                    "CYLINDRICAL",
                    "grid-system.cylindrical",
                    "a cylindrical grid: drawing aid only",
                ),
            ]),
            number("BUBBLESIZE", "grid-system.bubble", D::Length),
            // A grid system moved or turned (`UX x UY y RZ a`; RZ counterclockwise in degrees):
            // goes into `gui.grid.systems` with `x0`, `y0`, `rotation`.
            number("UX", "grid-system.origin", D::Length),
            number("UY", "grid-system.origin", D::Length),
            number("RZ", "grid-system.origin", D::Angle),
        ],
    ),
    kw(
        "GRIDS",
        "GRID",
        "grid",
        Positional::Free,
        &[
            text("LABEL", "grid.label"),
            text("DIR", "grid.dir").with(&[V::map("X"), V::map("Y")]),
            number("COORD", "grid.coord", D::Length),
            text("VISIBLE", "grid.visible"),
            text("BUBBLELOC", "grid.bubble").with(&[V::map("End"), V::map("Start")]),
        ],
    ),
    kw(
        "DIAPHRAGM NAMES",
        "DIAPHRAGM",
        "diaphragm",
        Positional::Free,
        &[text("TYPE", "diaphragm.type").with(&[V::map("RIGID"), V::map("SEMIRIGID")])],
    ),
    kw(
        "MATERIAL PROPERTIES",
        "MATERIAL",
        "material",
        Positional::Free,
        &[
            text("TYPE", "material.type").with(&[
                V::map("Steel"),
                V::map("Rebar"),
                V::map("Tendon"),
                V::map("ColdFormed"),
                V::map("Concrete"),
                V::map("Aluminum"),
                V::map("Masonry"),
                V::map("Other"),
                V::map("NoDesign"),
            ]),
            K::ignore("GRADE", "material.grade", One, "a label for design"),
            number("WEIGHTPERVOLUME", "material.weight", D::WeightDensity),
            text("SYMTYPE", "material.symmetry").with(&[
                V::map("Isotropic"),
                V::map("Uniaxial"),
                V::map("Orthotropic"),
                V::drop(
                    "Anisotropic",
                    "material.anisotropic",
                    "anisotropic materials are not analysed: the objects using it are left out",
                ),
            ]),
            number("E", "material.e", D::Pressure),
            number("U", "material.nu", D::None),
            // An orthotropic material: `E1 E2 E3`,
            // `U1 U2 U3` (u12, u13, u23) and `G1 G2 G3` (g12, g13, g23); a value of 0 is left out.
            number("E1", "material.orthotropic", D::Pressure),
            number("E2", "material.orthotropic", D::Pressure),
            number("E3", "material.orthotropic", D::Pressure),
            number("U1", "material.orthotropic", D::None),
            number("U2", "material.orthotropic", D::None),
            number("U3", "material.orthotropic", D::None),
            number("G1", "material.orthotropic", D::Pressure),
            number("G2", "material.orthotropic", D::Pressure),
            number("G3", "material.orthotropic", D::Pressure),
            K::ignore(
                "G",
                "material.g",
                One,
                "isotropic materials: G follows from E and U (the text model keeps no separate G)",
            ),
            K::ignore(
                "A",
                "material.thermal",
                One,
                "thermal expansion: OSAB has no temperature loads",
            ),
            K::ignore(
                "A1",
                "material.thermal",
                One,
                "thermal expansion: OSAB has no temperature loads",
            ),
            K::ignore(
                "A2",
                "material.thermal",
                One,
                "thermal expansion: OSAB has no temperature loads",
            ),
            K::ignore(
                "A3",
                "material.thermal",
                One,
                "thermal expansion: OSAB has no temperature loads",
            ),
            number("FY", "material.strength", D::Pressure),
            number("FU", "material.strength", D::Pressure),
            number("FC", "material.strength", D::Pressure),
            K::ignore(
                "FYE",
                "material.expected",
                One,
                "expected strengths: design only",
            ),
            K::ignore(
                "FUE",
                "material.expected",
                One,
                "expected strengths: design only",
            ),
            text("HYSTYPE", "material.nonlinear.hysteresis").with(&[
                V::map("Concrete"),
                V::map("Kinematic"),
                V::map("Takeda"),
                V::map("Isotropic"),
                V::map("Pivot"),
                V::ignore(
                    "Elastic",
                    "material.nonlinear.elastic",
                    "elastic material hysteresis: linear material",
                ),
                V::drop(
                    "Degrading",
                    "material.nonlinear.hysteresis.unsupported",
                    "Degrading material hysteresis is not supported by OSAB: material nonlinear curve left out",
                )
                .warn(),
                V::drop(
                    "BRB Hardening",
                    "material.nonlinear.hysteresis.unsupported",
                    "BRB Hardening material hysteresis is not supported by OSAB: material nonlinear curve left out",
                )
                .warn(),
            ]),
            text("SSTYPE", "material.nonlinear.curve").with(&[
                V::map("Mander"),
                V::map("Simple"),
                V::map("User"),
            ]),
            number("STRAINATHARDENING", "material.nonlinear.curve", D::None),
            number("STRAINATMAXSTRESS", "material.nonlinear.curve", D::None),
            number("STRAINATRUPTURE", "material.nonlinear.curve", D::None),
            number("STRAINATULTIMATE", "material.nonlinear.curve", D::None),
            number("STRAINATFC", "material.nonlinear.curve", D::None),
            number("FINALSLOPE", "material.nonlinear.curve", D::None),
            number("IOTENSION", "material.nonlinear.limits", D::None),
            number("LSTENSION", "material.nonlinear.limits", D::None),
            number("CPTENSION", "material.nonlinear.limits", D::None),
            number("IOCOMPRESSION", "material.nonlinear.limits", D::None),
            number("LSCOMPRESSION", "material.nonlinear.limits", D::None),
            number("CPCOMPRESSION", "material.nonlinear.limits", D::None),
            number("ENERGYDEGFACT", "material.nonlinear.hysteresis", D::None),
            number("ALPHA1", "material.nonlinear.pivot", D::None),
            number("ALPHA2", "material.nonlinear.pivot", D::None),
            number("BETA1", "material.nonlinear.pivot", D::None),
            number("BETA2", "material.nonlinear.pivot", D::None),
            number("ETA", "material.nonlinear.pivot", D::None),
            K::ignore(
                "IGNORETENSIONACCEPTANCE",
                "material.nonlinear.ignore-tension",
                One,
                "tension acceptance option: OSAB uses the explicit tension and compression limits",
            ),
            K::ignore(
                "DESIGNTYPE",
                "material.design-type",
                One,
                "the design type of a material of type Other: design only",
            ),
            number("STRAIN", "material.nonlinear.points", D::None),
            number("STRESS", "material.nonlinear.points", D::None),
            text("POINTID", "material.nonlinear.points"),
            K::ignore("ALUMTYPE", "material.aluminum", One, "aluminum design data"),
            K::ignore("ALLOY", "material.aluminum", One, "aluminum design data"),
            K::ignore("FCY", "material.aluminum", One, "aluminum design data"),
            K::ignore("FTY", "material.aluminum", One, "aluminum design data"),
            K::ignore("FTU", "material.aluminum", One, "aluminum design data"),
            K::ignore("FSU", "material.aluminum", One, "aluminum design data"),
            text("TIMEDEPENDENTE", "material.time-dependent").with(&[V::map("Yes"), V::map("No")]),
            number("MODULUSFACTOR", "material.time-dependent", D::None),
            text("TIMEDEPENDENTCREEP", "material.time-dependent")
                .with(&[V::map("Yes"), V::map("No")]),
            number("CREEPFACTOR", "material.time-dependent", D::None),
            text("TIMEDEPENDENTSHRINKAGE", "material.time-dependent")
                .with(&[V::map("Yes"), V::map("No")]),
            number("SHRINKAGEFACTOR", "material.time-dependent", D::None),
            text("TIMEDEPCONCCODE", "material.time-dependent"),
            number("RELHUMIDITY", "material.time-dependent", D::None),
            number("SHRINKSTARTAGE", "material.time-dependent", D::None),
        ],
    ),
    kw(
        "FRAME SECTIONS",
        "FRAMESECTION",
        "frame-section",
        Positional::Free,
        &[
            text("MATERIAL", "frame-section.material"),
            text("SHAPE", "frame-section.shape").with(&[
                V::map("Concrete Rectangular"),
                V::map("Concrete Circle"),
                V::map("Steel I/Wide Flange"),
                V::map("General"),
                V::map("Steel Channel"),
                V::map("Steel Tee"),
                V::map("Steel Angle"),
                V::map("Steel Double Angle"),
                V::map("Steel Double Channel"),
                V::map("Steel Tube"),
                V::map("Steel Pipe"),
                V::map("Steel Plate"),
                V::map("Steel Rod"),
                V::map("Concrete Tee"),
                V::map("Concrete L"),
                V::map("Concrete Pipe"),
                V::map("Concrete Box"),
                V::map("Concrete Cross"),
                V::map("Concrete Trapezoid"),
                V::map("Filled Steel Tube"),
                V::map("Filled Steel Pipe"),
                V::map("Concrete Encasement Rectangle"),
                V::map("Concrete Encasement Circle"),
                V::drop(
                    "Cold Formed C",
                    "frame-section.cold-formed",
                    "a cold-formed section, whose properties OSAB does not work out from the text: the frames using it are left out, and the model may not run without them; give those frames another section in the model the text came from and write its text again",
                ),
                V::drop(
                    "Cold Formed Hat",
                    "frame-section.cold-formed",
                    "a cold-formed section, whose properties OSAB does not work out from the text: the frames using it are left out, and the model may not run without them; give those frames another section in the model the text came from and write its text again",
                ),
                V::drop(
                    "Cold Formed Z",
                    "frame-section.cold-formed",
                    "a cold-formed section, whose properties OSAB does not work out from the text: the frames using it are left out, and the model may not run without them; give those frames another section in the model the text came from and write its text again",
                ),
                V::drop(
                    "Auto Select",
                    "frame-section.auto-select",
                    "an auto select list (design picks the section): the frames using it are left out",
                ),
                V::drop(
                    "SD Section",
                    "frame-section.sd",
                    "a section designer section, whose properties the text file does not hold: the frames using it are left out, and the model may not run without them; give those frames another section in the model the text came from and write its text again",
                ),
                V::map("Nonprismatic"),
            ]),
            // The catalogue file of the sections after it; a catalogue section's SHAPE is its name there.
            text("FILE", "frame-section.catalogue"),
            number("D", "frame-section.dims", D::Length),
            number("B", "frame-section.dims", D::Length),
            number("TF", "frame-section.dims", D::Length),
            number("TW", "frame-section.dims", D::Length),
            // Bottom flange width and thickness (I), web thickness at the tip (concrete tee and L), bottom
            // width (trapezoid), wall thickness (pipes), gap (double shapes), root fillet radius.
            number("BB", "frame-section.dims", D::Length),
            number("TFB", "frame-section.dims", D::Length),
            number("TWB", "frame-section.dims", D::Length),
            number("T", "frame-section.dims", D::Length),
            number("DIS", "frame-section.dims", D::Length),
            number("R", "frame-section.fillet", D::Length),
            text("FILLMATERIAL", "frame-section.composite"),
            text("ENCASEMENTMATERIAL", "frame-section.composite"),
            text("EMBEDDEDSECTION", "frame-section.composite"),
            text("IGNOREFLANGEAREA", "frame-section.ignore-flange").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "frame-section.ignore-flange.yes",
                    "the option to leave the flange out is not read: the whole tee or L used",
                ),
            ]),
            text("JOISTSHAPE", "frame-section.joist"),
            text("AUTORIGIDZONEAREA", "frame-section.stiff-zone"),
            K::ignore("NOTES", "frame-section.notes", One, NOTES),
            number("NOTIONALUSERVALUE", "frame-section.notional", D::Length),
            number("AREA", "frame-section.general", D::Area),
            number("AS2", "frame-section.general", D::Area),
            number("AS3", "frame-section.general", D::Area),
            number("I33", "frame-section.general", D::Inertia),
            number("I22", "frame-section.general", D::Inertia),
            number("I23", "frame-section.general", D::Inertia),
            number("TORSION", "frame-section.general", D::Inertia),
            K::ignore("S33POS", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("S33NEG", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("S22POS", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("S22NEG", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("Z33", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("Z22", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("R33", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore("R22", "frame-section.design", One, DESIGN_PROPERTY),
            K::ignore(
                "AUTOSELECTDESIGNTYPE",
                "frame-section.design",
                One,
                DESIGN_PROPERTY,
            ),
            FRAME_MODIFIERS[0],
            FRAME_MODIFIERS[1],
            FRAME_MODIFIERS[2],
            FRAME_MODIFIERS[3],
            FRAME_MODIFIERS[4],
            FRAME_MODIFIERS[5],
            FRAME_MODIFIERS[6],
            FRAME_MODIFIERS[7],
        ],
    ),
    kw(
        "SLAB PROPERTIES",
        "SHELLPROP",
        "shell-prop",
        Positional::Free,
        &[
            text("PROPTYPE", "shell-prop.type").with(&[V::map("Slab")]),
            text("MATERIAL", "shell-prop.material"),
            text("MODELINGTYPE", "shell-prop.modeling").with(MODELING_TYPES),
            text("SLABTYPE", "shell-prop.slab-type").with(&[
                V::map("Slab"),
                V::map("Drop"),
                V::map("Stiff"),
                V::drop(
                    "Ribbed",
                    "shell-prop.ribbed",
                    "ribbed and waffle slabs are not analysed: the areas using it are left out",
                ),
                V::drop(
                    "Waffle",
                    "shell-prop.ribbed",
                    "ribbed and waffle slabs are not analysed: the areas using it are left out",
                ),
            ]),
            number("SLABTHICKNESS", "shell-prop.thickness", D::Length),
            text("ONEWAYLOADDIST", "shell-prop.one-way"),
            K::ignore("NOTES", "shell-prop.notes", One, NOTES),
            number("NOTIONALUSERVALUE", "shell-prop.notional", D::Length),
            SHELL_MODIFIERS[0],
            SHELL_MODIFIERS[1],
            SHELL_MODIFIERS[2],
            SHELL_MODIFIERS[3],
            SHELL_MODIFIERS[4],
            SHELL_MODIFIERS[5],
            SHELL_MODIFIERS[6],
            SHELL_MODIFIERS[7],
            SHELL_MODIFIERS[8],
            SHELL_MODIFIERS[9],
        ],
    ),
    kw(
        "WALL PROPERTIES",
        "SHELLPROP",
        "shell-prop",
        Positional::Free,
        &[
            text("PROPTYPE", "shell-prop.type").with(&[V::map("Wall")]),
            text("MATERIAL", "shell-prop.material"),
            text("MODELINGTYPE", "shell-prop.modeling").with(MODELING_TYPES),
            number("WALLTHICKNESS", "shell-prop.thickness", D::Length),
            text("AUTORIGIDZONEAREA", "shell-prop.stiff-zone"),
            K::ignore("NOTES", "shell-prop.notes", One, NOTES),
            number("NOTIONALUSERVALUE", "shell-prop.notional", D::Length),
            SHELL_MODIFIERS[0],
            SHELL_MODIFIERS[1],
            SHELL_MODIFIERS[2],
            SHELL_MODIFIERS[3],
            SHELL_MODIFIERS[4],
            SHELL_MODIFIERS[5],
            SHELL_MODIFIERS[6],
            SHELL_MODIFIERS[7],
            SHELL_MODIFIERS[8],
            SHELL_MODIFIERS[9],
        ],
    ),
    kw(
        "DECK PROPERTIES",
        "SHELLPROP",
        "deck-prop",
        Positional::Free,
        &[
            text("PROPTYPE", "deck-prop.type").with(&[V::map("Deck")]),
            text("DECKTYPE", "deck-prop.deck").with(&[
                V::map("Filled"),
                V::map("Unfilled"),
                V::map("Solid Slab"),
            ]),
            text("CONCMATERIAL", "deck-prop.deck"),
            text("DECKMATERIAL", "deck-prop.deck"),
            number("DECKSLABDEPTH", "deck-prop.deck", D::Length),
            number("DECKRIBDEPTH", "deck-prop.deck", D::Length),
            number("DECKRIBWIDTHTOP", "deck-prop.deck", D::Length),
            number("DECKRIBWIDTHBOTTOM", "deck-prop.deck", D::Length),
            number("DECKRIBSPACING", "deck-prop.deck", D::Length),
            number("DECKSHEARTHICKNESS", "deck-prop.deck", D::Length),
            // The steel deck's weight per area.
            number("DECKUNITWEIGHT", "deck-prop.deck", D::Pressure),
            K::ignore("SHEARSTUDDIAM", "deck-prop.studs", One, "composite design"),
            K::ignore("SHEARSTUDHEIGHT", "deck-prop.studs", One, "composite design"),
            K::ignore("SHEARSTUDFU", "deck-prop.studs", One, "composite design"),
            SHELL_MODIFIERS[0],
            SHELL_MODIFIERS[1],
            SHELL_MODIFIERS[2],
            SHELL_MODIFIERS[3],
            SHELL_MODIFIERS[4],
            SHELL_MODIFIERS[5],
            SHELL_MODIFIERS[6],
            SHELL_MODIFIERS[7],
            SHELL_MODIFIERS[8],
            SHELL_MODIFIERS[9],
            K::ignore("NOTES", "shell-prop.notes", One, NOTES),
        ],
    ),
    kw(
        "PIER/SPANDREL NAMES",
        "PIERNAME",
        "pier-name",
        Positional::Free,
        &[],
    ),
    kw(
        "PIER/SPANDREL NAMES",
        "SPANDRELNAME",
        "spandrel-name",
        Positional::Free,
        &[text("MULTISTORY", "spandrel-name.multi-story")],
    ),
    kw(
        "POINT SPRING PROPERTIES",
        "POINTSPRING",
        "point-spring",
        Positional::Free,
        &[
            number("UX", "point-spring.stiffness", D::Spring),
            number("UY", "point-spring.stiffness", D::Spring),
            number("UZ", "point-spring.stiffness", D::Spring),
            number("RX", "point-spring.stiffness", D::RotSpring),
            number("RY", "point-spring.stiffness", D::RotSpring),
            number("RZ", "point-spring.stiffness", D::RotSpring),
            text("NONLINEAROPTION", "point-spring.nonlinear")
                .with(&[V::map("NONE"), V::map("COMPRESSIONONLY"), V::map("TENSIONONLY")]),
            text("NONLINEARSPECOPTION", "point-spring.nonlinear").with(&[
                V::map("QUICK"),
                V::drop(
                    "LINKS",
                    "point-spring.links",
                    "a spring given by link properties (perhaps nonlinear) is not read: the spring acts both ways with its stiffness",
                ),
            ]),
        ],
    ),
    kw(
        "AREA SPRING PROPERTIES",
        "AREASPRING",
        "area-spring",
        Positional::Free,
        &[
            number("U1", "area-spring.stiffness", D::AreaSpring),
            number("U2", "area-spring.stiffness", D::AreaSpring),
            number("U3", "area-spring.stiffness", D::AreaSpring),
            text("NONLINEAROPT3", "area-spring.nonlinear").with(&[V::map("Compression Only")]),
        ],
    ),
    // `LINESPRING "s" U1 k U2 k U3 k R1 k` (per length); a nonlinear option is reported on
    // the frames using it, which keep the linear stiffness.
    kw(
        "LINE SPRING PROPERTIES",
        "LINESPRING",
        "line-spring",
        Positional::Free,
        &[
            number("U1", "line-spring.stiffness", D::LineSpring),
            number("U2", "line-spring.stiffness", D::LineSpring),
            number("U3", "line-spring.stiffness", D::LineSpring),
            number("R1", "line-spring.stiffness", D::Force),
            text("NONLINEAROPT2", "line-spring.nonlinear").with(&[V::map("None (Linear)"), V::map("Compression Only")]),
            text("NONLINEAROPT3", "line-spring.nonlinear").with(&[V::map("None (Linear)"), V::map("Compression Only")]),
        ],
    ),
    // `LINKPROP "k" TYPE "LINEAR"`, one record per direction used `LINKPROP "k" DOF "U1" [FIXED "Yes"]` and its
    // stiffness `LINKPROP "k" U1STIFF k`. Another type is held back; DJ2, DJ3 and mass keys: no spelling seen yet.
    kw(
        "NONPRISMATIC SECTIONS",
        "NONPRISMATICSECTION",
        "nonprismatic",
        Positional::Free,
        &[
            text("STARTSEC", "nonprismatic.sections"),
            text("ENDSEC", "nonprismatic.sections"),
            number("VLENGTH", "nonprismatic.length", D::None),
            number("FLENGTH", "nonprismatic.length", D::Length),
            text("VARI3", "nonprismatic.variation").with(VARIATIONS),
            text("VARI2", "nonprismatic.variation").with(VARIATIONS),
        ],
    ),
    kw(
        "LINK PROPERTIES",
        "LINKPROP",
        "link-prop",
        Positional::Free,
        &[
            text("TYPE", "link-prop.type").with(&[
                V::map("LINEAR"),
                V::map("GAP"),
                V::map("HOOK"),
                V::map("MULTILINEAR ELASTIC"),
                V::map("MULTILINEAR PLASTIC"),
            ]),
            K::ignore(
                "LINKPROP",
                "link-prop.duplicate",
                One,
                "repeated link property name in record",
            ),
            text("DOF", "link-prop.dof").with(&[
                V::map("U1"),
                V::map("U2"),
                V::map("U3"),
                V::map("R1"),
                V::map("R2"),
                V::map("R3"),
            ]),
            text("FIXED", "link-prop.dof"),
            number("KE", "link-prop.effective", D::Spring),
            K::ignore(
                "CE",
                "link-prop.damping",
                One,
                "effective link damping is not used in OSAB",
            ),
            text("NONLIN", "link-prop.law").with(&[V::map("Yes")]),
            text("HYSTYPE", "link-prop.hysteresis").with(&[
                V::map("Kinematic"),
                V::map("Takeda"),
                V::map("Pivot"),
                V::map("Isotropic"),
            ]),
            number("ALPHA1", "link-prop.pivot", D::None),
            number("ALPHA2", "link-prop.pivot", D::None),
            number("BETA1", "link-prop.pivot", D::None),
            number("BETA2", "link-prop.pivot", D::None),
            number("ETA", "link-prop.pivot", D::None),
            number("K", "link-prop.engaged", D::Spring),
            number("OPEN", "link-prop.opening", D::Length),
            // A direction's stiffness (`U1STIFF` written by the program; the others by the same pattern).
            number("U1STIFF", "link-prop.stiffness", D::Spring),
            number("U2STIFF", "link-prop.stiffness", D::Spring),
            number("U3STIFF", "link-prop.stiffness", D::Spring),
            number("R1STIFF", "link-prop.stiffness", D::RotSpring),
            number("R2STIFF", "link-prop.stiffness", D::RotSpring),
            number("R3STIFF", "link-prop.stiffness", D::RotSpring),
            // Where the shear of U2 / U3 is measured, from end j: `DOF "U2" DJ d`.
            number("DJ", "link-prop.dj", D::Length),
        ],
    ),
    kw(
        "LINK PROPERTIES",
        "LINKPROPFORCEDISPL",
        "link-prop.points",
        Positional::Free,
        &[
            number("DISPL", "link-prop.points", D::Length),
            number("FORCE", "link-prop.points", D::Force),
        ],
    ),
    kw(
        "CONCRETE SECTIONS",
        "CONCRETESECTION",
        "concrete-section",
        Positional::Fixed(1),
        &[
            text("LONGBARMATERIAL", "concrete-section.long-bar-material"),
            text("TYPE", "concrete-section.type").with(&[V::map("Column"), V::map("Beam")]),
            text("PATTERN", "concrete-section.pattern"),
            number("COVER", "concrete-section.cover", D::Length),
            number("LONGBARAREA", "concrete-section.long-bar-area", D::Area),
            number("CONFINEBARAREA", "concrete-section.confine-bar-area", D::Area),
            K::ignore(
                "CONFINEBARMATERIAL",
                "concrete-section.design",
                One,
                "confinement bar material: not used for unconfined fiber sections",
            ),
            K::ignore(
                "TRANSREINF",
                "concrete-section.design",
                One,
                "transverse reinforcement type: not used for unconfined fiber sections",
            ),
            K::ignore(
                "DESIGNCHECK",
                "concrete-section.design",
                One,
                "concrete design check flag: no effect on analysis",
            ),
            K::ignore(
                "CONFINEBARSPACING",
                "concrete-section.design",
                One,
                "confinement bar spacing: not used for unconfined fiber sections",
            ),
            K::ignore(
                "NUMCONFINEBARS2",
                "concrete-section.design",
                One,
                "confinement bar count: not used for unconfined fiber sections",
            ),
            K::ignore(
                "NUMCONFINEBARS3",
                "concrete-section.design",
                One,
                "confinement bar count: not used for unconfined fiber sections",
            ),
            K::ignore(
                "COVERTOP",
                "concrete-section.beam",
                One,
                "beam top cover (read for cracked cases)",
            ),
            K::ignore(
                "COVERBOTTOM",
                "concrete-section.beam",
                One,
                "beam bottom cover (read for cracked cases)",
            ),
            K::ignore("ATI", "concrete-section.beam", One, "beam top rebar area at I-end"),
            K::ignore("ABI", "concrete-section.beam", One, "beam bottom rebar area at I-end"),
            K::ignore("ATJ", "concrete-section.beam", One, "beam top rebar area at J-end"),
            K::ignore("ABJ", "concrete-section.beam", One, "beam bottom rebar area at J-end"),
        ],
    ),
    kw(
        "FRAME HINGE PROPERTIES",
        "HINGE",
        "hinge-prop",
        Positional::Free,
        &[
            text("BEHAVIOR", "hinge-prop.behavior").with(&[
                V::map("Deformation Controlled"),
                V::drop(
                    "Force Controlled",
                    "hinge-prop.behavior.force",
                    "force-controlled hinges are not converted: the hinges using it are left out",
                )
                .warn(),
            ]),
            text("DOF", "hinge-prop.dof").with(&[
                V::map("P"),
                V::map("V2"),
                V::map("V3"),
                V::map("T"),
                V::map("M2"),
                V::map("M3"),
                V::map("FiberPM3"),
                V::map("FiberPM2M3"),
                V::map("Parametric Concrete PM2M3"),
                V::drop(
                    "PM2",
                    "hinge-prop.dof.interacting",
                    "interacting P-M hinges are not converted: the hinges using it are left out",
                )
                .warn(),
                V::drop(
                    "PM3",
                    "hinge-prop.dof.interacting",
                    "interacting P-M hinges are not converted: the hinges using it are left out",
                )
                .warn(),
                V::drop(
                    "PM2M3",
                    "hinge-prop.dof.interacting",
                    "interacting P-M hinges are not converted: the hinges using it are left out",
                )
                .warn(),
                V::drop(
                    "M2M3",
                    "hinge-prop.dof.interacting",
                    "interacting P-M hinges are not converted: the hinges using it are left out",
                )
                .warn(),
            ]),
            text("TYPE", "hinge-prop.type").with(&[
                V::map("Moment-Rotation"),
                V::map("Force-Deformation"),
                V::drop(
                    "Moment-Curvature",
                    "hinge-prop.type.curvature",
                    "moment-curvature hinges are not converted: the hinges using it are left out",
                )
                .warn(),
            ]),
            text("BEYONDPOINTE", "hinge-prop.beyond").with(&[
                V::map("Extrapolate"),
                V::map("Zero"),
                V::map("Drops to Zero"),
            ]),
            text("CDPOINTSEXPOSED", "hinge-prop.cd-point").with(&[
                V::map("No"),
                V::map("Yes"),
            ]),
            text("HYSTYPE", "hinge-prop.hysteresis").with(&[
                V::map("Kinematic"),
                V::map("Takeda"),
                V::map("Pivot"),
                V::map("Isotropic"),
                V::drop(
                    "Concrete",
                    "hinge-prop.hysteresis.other",
                    "only kinematic, Takeda, pivot and isotropic hinge hysteresis rules are converted",
                )
                .warn(),
            ]),
            number("ALPHA1", "hinge-prop.pivot", D::None),
            number("ALPHA2", "hinge-prop.pivot", D::None),
            number("BETA1", "hinge-prop.pivot", D::None),
            number("BETA2", "hinge-prop.pivot", D::None),
            number("ETA", "hinge-prop.pivot", D::None),
            number("MOMENTSFP", "hinge-prop.scale", D::Moment),
            number("MOMENTSFN", "hinge-prop.scale", D::Moment),
            number("ROTATIONSFP", "hinge-prop.scale", D::None),
            number("ROTATIONSFN", "hinge-prop.scale", D::None),
            number("FORCESFP", "hinge-prop.scale", D::Force),
            text("FROMSECTION", "hinge-prop.fiber.from-section")
                .with(&[V::map("No"), V::map("Yes")]),
            number("HINGELENGTH", "hinge-prop.fiber.length", D::Length),
            number("HINGERELLENGTH", "hinge-prop.fiber.rel-length", D::None),
            K::map("FIBERDATA", "hinge-prop.fiber.data", Zero, None),
            number("AREA", "hinge-prop.fiber.area", D::Area),
            number("COORD2", "hinge-prop.fiber.coord2", D::Length),
            number("COORD3", "hinge-prop.fiber.coord3", D::Length),
            text("MATERIAL", "hinge-prop.fiber.material"),
            K::ignore(
                "SSCURVE",
                "hinge-prop.fiber.sscurve",
                One,
                "stress-strain curve label: OSAB uses the material's nonlinear curve directly",
            ),
            number("FORCESFN", "hinge-prop.scale", D::Force),
            number("DISPLSFP", "hinge-prop.scale", D::Length),
            number("DISPLSFN", "hinge-prop.scale", D::Length),
            number("IO", "hinge-prop.limits", D::None),
            number("LS", "hinge-prop.limits", D::None),
            number("CP", "hinge-prop.limits", D::None),
            number("-IO", "hinge-prop.limits", D::None),
            number("-LS", "hinge-prop.limits", D::None),
            number("-CP", "hinge-prop.limits", D::None),
            K::ignore("CURVATURESFP", "hinge-prop.curvature", One, "moment-curvature scale factor"),
            K::ignore("CURVATURESFN", "hinge-prop.curvature", One, "moment-curvature scale factor"),
            K::ignore("USEYIELDFORCEASSF", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCESFTENSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCESFCOMPRESSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCESFBENDING2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCESFBENDING3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMSFTENSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMSFCOMPRESSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMSFBENDING2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMSFBENDING3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("YIELDSURFALPHACOMPRESSION2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("YIELDSURFALPHACOMPRESSION3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("YIELDSURFALPHATENSION2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("YIELDSURFALPHATENSION3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("YIELDSURFBETA", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("YIELDSURFGAMMA", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("CURVESHAPE", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("ISSTRENGTHLOSS", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCEUOVERB", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCEDOVERBAXIAL", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("FORCEDOVERBBENDING", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("AXIALFORCEBALANCEDOVERCOMPSF", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMUTENSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMUCOMPRESSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMUBENDING2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMUBENDING3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMCBENDING2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMCBENDING3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMETENSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMECOMPRESSION", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMEBENDING2", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMEBENDING3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMDOVERCBENDING", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("CYCLICDEGRADATIONTYPE", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFORMATIONCAPACITYTYPE", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFCAPBENDING3LEVELIO", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFCAPBENDING3LEVELLS", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFCAPBENDING3LEVELCP", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("DEFCAPBENDING2OVERBENDING3", "hinge-prop.parametric", One, "parametric PM2M3 parameter: replaced by section fibers"),
            K::ignore("INTSURFACE", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("PCURVE", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("ROTATIONSF", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("SYMMETRIC", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("NPOINTS", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("INTSYMMETRIC", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("INTPSCALE", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("INTM3SCALE", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("INTPOINT", "hinge-prop.pm", Many, "interacting P-M hinge data"),
            K::ignore("FORCES", "hinge-prop.pm", Many, "interacting P-M hinge data"),
            K::ignore("ACCEPTANCE", "hinge-prop.pm", Many, "interacting P-M hinge data"),
            K::ignore("P", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("M3", "hinge-prop.pm", One, "interacting P-M hinge data"),
            K::ignore("M2", "hinge-prop.pm", One, "interacting P-M hinge data"),
        ],
    ),
    kw(
        "FRAME HINGE ASSIGNMENTS",
        "HINGEASSIGN",
        "hinge-assign",
        Positional::Fixed(2),
        &[
            text("HINGEDISTRTYPE", "hinge-assign.dist").with(&[
                V::map("User Defined"),
                V::map("Nonlinear Beam Column"),
                V::drop(
                    "Auto",
                    "hinge-assign.auto",
                    "automatic hinge distributions are not converted",
                )
                .warn(),
            ]),
            text("HINGELENTYPE", "hinge-assign.len-type").with(&[V::map("Rel"), V::map("Abs")]),
            number("HINGELENREL", "hinge-assign.len-rel", D::None),
            number("HINGELENABS", "hinge-assign.len-abs", D::Length),
            text("HINGEPROP", "hinge-assign.prop"),
            text("LOCATIONTYPE", "hinge-assign.loc").with(&[
                V::map("RelDist"),
                V::map("IEndOffset"),
                V::map("JEndOffset"),
            ]),
            number("RDISTANCE", "hinge-assign.at", D::None),
            number("DISTANCE", "hinge-assign.distance", D::Length),
            text("LENGTHOWTYPE", "hinge-assign.length").with(&[V::map("None")]),
            K::ignore(
                "SAVEINDIVFIBER",
                "hinge-assign.fiber-save",
                One,
                "individual fiber output flag: no effect on OSAB",
            ),
        ],
    ),
    kw(
        "FRAME HINGE OVERWRITES",
        "HINGEOVERWRITE",
        "hinge-overwrite",
        Positional::Fixed(2),
        &[
            text("AUTOSUBDIVIDE", "hinge-overwrite.subdivide").with(YES_NO),
            number("AUTOSUBDIVIDERELLENGTH", "hinge-overwrite.rel-length", D::None),
            text("AUTOSUBDIVIDEHINGELENOW", "hinge-overwrite.hinge-len").with(&[
                V::ignore("No", "hinge-overwrite.hinge-len", "default auto-subdivide hinge length"),
                V::drop(
                    "Yes",
                    "hinge-overwrite.hinge-len.yes",
                    "auto-subdivide hinge length overwrite is not supported",
                )
                .warn(),
            ]),
            text("DONOTDROPLOAD", "hinge-overwrite.do-not-drop").with(&[
                V::ignore("No", "hinge-overwrite.do-not-drop", "default load-drop behavior"),
                V::drop(
                    "Yes",
                    "hinge-overwrite.do-not-drop.yes",
                    "do-not-drop-load hinge overwrite is not supported",
                )
                .warn(),
            ]),
            number("LIMITINGNEGSTIFFRATIO", "hinge-overwrite.ratio", D::None),
        ],
    ),
    kw(
        "LINK CONNECTIVITIES",
        "LINK",
        "link",
        Positional::Free,
        &[
            K::map("POINT1", "link.ends", Many, None),
            K::map("POINT2", "link.ends", Many, None),
        ],
    ),
    kw(
        "LINK ASSIGNS",
        "LINKASSIGN",
        "link-assign",
        Positional::Free,
        &[
            text("PROPERTY", "link.property"),
            number("ANG", "link.angle", D::Angle),
        ],
    ),
    kw(
        "LINE GAUGE PROPERTIES",
        "LINEGAUGEPROP",
        "line-gauge-prop",
        Positional::Free,
        &[
            text("DIRECTION", "line-gauge-prop.direction").with(&[V::map("U1")]),
            text("ENABLEACCEPTANCE", "line-gauge-prop.acceptance").with(YES_NO),
            number("IOPOS", "line-gauge-prop.limits", D::None),
            number("LSPOS", "line-gauge-prop.limits", D::None),
            number("CPPOS", "line-gauge-prop.limits", D::None),
            number("IONEG", "line-gauge-prop.limits", D::None),
            number("LSNEG", "line-gauge-prop.limits", D::None),
            number("CPNEG", "line-gauge-prop.limits", D::None),
        ],
    ),
    kw(
        "AREA GAUGE PROPERTIES",
        "AREAGAUGEPROP",
        "area-gauge-prop",
        Positional::Free,
        &[
            text("TYPE", "area-gauge-prop.type").with(&[V::map("Rotation"), V::map("Shear")]),
            text("DIRECTION", "area-gauge-prop.direction")
                .with(&[V::map("Pier"), V::map("Spandrel")]),
            text("ENABLEACCEPTANCE", "area-gauge-prop.acceptance").with(YES_NO),
            number("IOPOS", "area-gauge-prop.limits", D::None),
            number("LSPOS", "area-gauge-prop.limits", D::None),
            number("CPPOS", "area-gauge-prop.limits", D::None),
            number("IONEG", "area-gauge-prop.limits", D::None),
            number("LSNEG", "area-gauge-prop.limits", D::None),
            number("CPNEG", "area-gauge-prop.limits", D::None),
        ],
    ),
    kw(
        "LINE GAUGE CONNECTIVITIES",
        "LINEGAUGEOBJECT",
        "line-gauge",
        Positional::Fixed(6),
        &[],
    ),
    kw(
        "AREA GAUGE CONNECTIVITIES",
        "AREAGAUGEOBJECT",
        "area-gauge",
        Positional::Fixed(10),
        &[],
    ),
    kw(
        "LINE GAUGE ASSIGNS",
        "LINEGAUGEASSIGN",
        "line-gauge-assign",
        Positional::Free,
        &[text("PROPERTY", "line-gauge-assign.property")],
    ),
    kw(
        "AREA GAUGE ASSIGNS",
        "AREAGAUGEASSIGN",
        "area-gauge-assign",
        Positional::Free,
        &[text("PROPERTY", "area-gauge-assign.property")],
    ),
    // `GROUP "g"` and one record per member `GROUP "g" POINT|LINE|AREA "label" "story"` or `LINK "label"`.
    kw(
        "GROUPS",
        "GROUP",
        "group",
        Positional::Free,
        &[
            K::map("POINT", "group.members", Many, None),
            K::map("LINE", "group.members", Many, None),
            K::map("AREA", "group.members", Many, None),
            K::map("LINK", "group.members", One, None),
            K::ignore(
                "STEELDESIGN",
                "group.design",
                Zero,
                "design only: no effect on analysis",
            ),
            K::ignore(
                "CONCRETEDESIGN",
                "group.design",
                Zero,
                "design only: no effect on analysis",
            ),
        ],
    ),
    kw(
        "POINT COORDINATES",
        "POINT",
        "point",
        Positional::Free,
        &[],
    ),
    kw(
        "LINE CONNECTIVITIES",
        "LINE",
        "line",
        Positional::Fixed(5),
        &[],
    ),
    kw(
        "AREA CONNECTIVITIES",
        "AREA",
        "area",
        Positional::Area,
        &[],
    ),
    kw(
        "POINT ASSIGNS",
        "POINTASSIGN",
        "point-assign",
        Positional::Free,
        &[
            text("RESTRAINT", "point.restraint"),
            text("DIAPH", "point.diaphragm"),
            K::ignore(
                "USERJOINT",
                "point.user",
                One,
                "a joint drawn by the user: no effect on results",
            ),
            text("SPRINGPROP", "point.spring"),
            text("INCLUDEINANALYSISMESH", "point.in-mesh"),
            number("MASSUXUY", "point.mass", D::Mass),
            number("MASSUZ", "point.mass", D::Mass),
            number("MASSRX", "point.mass", D::RotMass),
            number("MASSRY", "point.mass", D::RotMass),
            number("MASSRZ", "point.mass", D::RotMass),
        ],
    ),
    kw(
        "LINE ASSIGNS",
        "LINEASSIGN",
        "line-assign",
        Positional::Free,
        &[
            text("SECTION", "line.section"),
            number("ANG", "line.angle", D::Angle),
            text("RELEASE", "line.release"),
            number("LENGTHOFFI", "line.offsets", D::Length),
            number("LENGTHOFFJ", "line.offsets", D::Length),
            number("RIGIDZONE", "line.offsets", D::None),
            number("PROPMODA", "line.modifiers", D::None),
            number("PROPMODA2", "line.modifiers", D::None),
            number("PROPMODA3", "line.modifiers", D::None),
            number("PROPMODT", "line.modifiers", D::None),
            number("PROPMODI22", "line.modifiers", D::None),
            number("PROPMODI33", "line.modifiers", D::None),
            number("PROPMODM", "line.modifiers", D::None),
            number("PROPMODW", "line.modifiers", D::None),
            // Output stations: the largest spacing or the least number (the program writes one of them).
            number("MAXSTASPC", "line.stations", D::Length),
            number("MINNUMSTA", "line.stations", D::None),
            text("AUTOMESH", "line.automesh").with(&[
                V::map("YES"),
                V::drop(
                    "NO",
                    "line.automesh.no",
                    "the frame is not joined to joints and frames along it: OSAB always joins them",
                ),
            ]),
            text("MESHATINTERSECTIONS", "line.automesh").with(&[
                V::map("YES"),
                V::drop(
                    "NO",
                    "line.automesh.no",
                    "the frame is not joined to joints and frames along it: OSAB always joins them",
                ),
            ]),
            // The insertion point: the cardinal point and the transform on the main record, the joint
            // offsets on a record of their own with their axes (X, Y, Z read as local 1, 2, 3 under LOCAL).
            // Mirrors: no spelling seen in any file yet (an unknown when met).
            number("CARDINALPT", "line.insertion", D::None),
            text("TRANSFORMSTIFF", "line.insertion"),
            // Mirrors about local 2 and 3 (`MIRROR2 "Yes"`; MIRROR3 by the same pattern).
            text("MIRROR2", "line.insertion"),
            text("MIRROR3", "line.insertion"),
            text("SPRINGPROP", "line.spring"),
            number("OFFSETXI", "line.joint-offsets", D::Length),
            number("OFFSETYI", "line.joint-offsets", D::Length),
            number("OFFSETZI", "line.joint-offsets", D::Length),
            number("OFFSETXJ", "line.joint-offsets", D::Length),
            number("OFFSETYJ", "line.joint-offsets", D::Length),
            number("OFFSETZJ", "line.joint-offsets", D::Length),
            // Missing: global (the program writes only LOCAL).
            text("OFFSETSYS", "line.joint-offsets").with(&[V::map("LOCAL"), V::map("GLOBAL")]),
            text("PIER", "line.pier"),
            text("SPANDREL", "line.pier"),
            text("FLOORMESH", "line.in-mesh"),
            K::ignore(
                "DESIGN",
                "line.design",
                One,
                "the design procedure of the frame: design only",
            ),
            text("SELFWEIGHTOPTION", "line.self-weight").with(&[V::drop(
                "Full Length",
                "line.self-weight.full",
                "self weight over the full length between the joints is not done: OSAB's own rule for end offsets used",
            )]),
            K::ignore("MESHMINSEGMENTS", "line.segments", One, SEGMENTS),
            K::ignore("MINMESHSEGMENTS", "line.segments", One, SEGMENTS),
            K::ignore("MESHMAXSEGMENTLENGTH", "line.segments", One, SEGMENTS),
            K::ignore("MAXMESHSEGMENTLENGTH", "line.segments", One, SEGMENTS),
            // Frames and floors cracked in cracked cases: the program writes `"Yes"` on those so marked only.
            text("CONSIDERFLOORCRACKING", "line.cracking").with(YES_NO),
            // A partly fixed end: a spring with the release (`PARFIXM3I k`).
            K::drop("PARFIXPI", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXPJ", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXV2I", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXV2J", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXV3I", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXV3J", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXTI", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXTJ", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXM2I", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXM2J", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXM3I", "line.partial-fixity", One, PARTIAL_FIXITY),
            K::drop("PARFIXM3J", "line.partial-fixity", One, PARTIAL_FIXITY),
            number("REBARRATIOUSER", "line-assign.rebar-ratio", D::None),
        ],
    ),
    kw(
        "AREA ASSIGNS",
        "AREAASSIGN",
        "area-assign",
        Positional::Free,
        &[
            text("SECTION", "area.section"),
            text("DIAPH", "area.diaphragm"),
            text("OBJMESHTYPE", "area.mesh").with(&[
                V::map("DEFAULT"),
                V::map("NOAUTOMESH"),
                V::map("AUTOMESH"),
            ]),
            number("MESHHORIZ", "area.mesh", D::None),
            number("MESHVERT", "area.mesh", D::None),
            // A floor's own auto mesh: cut at the beams and walls it names (repeated key).
            text("MESHAT", "area.mesh").with(&[V::map("BEAMS"), V::map("WALLS")]),
            text("LINECONSTRAINT", "area.edge-constraint").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "area.edge-constraint.no",
                    "an area without edge constraints is not done: OSAB ties the joints on its edges",
                ),
            ]),
            text("MATERIALOVERWRITE", "area.material-overwrite"),
            text("CONSIDERFLOORCRACKING", "area.cracking").with(YES_NO),
            text("ADDRESTRAINT", "area.edge-restraints"),
            text("CARDINALPOINT", "area.insertion").with(&[
                V::map("MIDDLE"),
                V::map("TOP"),
                V::map("BOTTOM"),
            ]),
            text("TRANSFORMSTIFFNESSFOROFFSETS", "area.insertion"),
            number("ANG", "area.angle", D::Angle),
            number("PROPMODF11", "area.modifiers", D::None),
            number("PROPMODF22", "area.modifiers", D::None),
            number("PROPMODF12", "area.modifiers", D::None),
            number("PROPMODM11", "area.modifiers", D::None),
            number("PROPMODM22", "area.modifiers", D::None),
            number("PROPMODM12", "area.modifiers", D::None),
            number("PROPMODV13", "area.modifiers", D::None),
            number("PROPMODV23", "area.modifiers", D::None),
            number("PROPMODM", "area.modifiers", D::None),
            number("PROPMODW", "area.modifiers", D::None),
            text("OPENING", "area.opening"),
            text("PIER", "area.pier"),
            text("SPANDREL", "area.pier"),
            text("SPRINGPROP", "area.spring"),
            number("REBARRATIOUSER", "area-assign.rebar-ratio", D::None),
        ],
    ),
    KeywordRule {
        section: "AREA ASSIGNS",
        keyword: "AREAEDGERELEASE",
        id: "area.edge-release",
        positional: Positional::Free,
        status: Status::Drop("edge releases of shells are not done: the edges stay connected"),
        keys: &[],
    },
    kw(
        "AREA ASSIGNS",
        "AREAUSERMESH",
        "area.user-mesh",
        Positional::Free,
        &[
            number("NUMPOINTS", "area.user-mesh.size", D::None),
            number("NUMQUADS", "area.user-mesh.size", D::None),
            K::map("POINT", "area.user-mesh.point", Many, Some(D::Length)),
            K::map("QUAD", "area.user-mesh.quad", Many, Some(D::None)),
        ],
    ),
    kw(
        "AREA ASSIGNS",
        "AREAWALLHINGEREINF",
        "area-wall-reinf",
        Positional::Free,
        &[
            text("WALLHINGEREINFTYPE", "area-wall-reinf.type").with(&[
                V::map("UNIFORMREBARPERCENT"),
                V::drop(
                    "SPECIFIEDREBARLAYOUT",
                    "area-wall-reinf.specified",
                    SPECIFIED_WALL_LAYOUT,
                )
                .warn(),
            ]),
            number("VERTREBARRATIO", "area-wall-reinf.vertical", D::None),
            text("REBARMATFLEXURE", "area-wall-reinf.steel"),
            number("HORZREBARRATIO", "area-wall-reinf.horizontal", D::None),
            K::drop(
                "REBARMATSHEAR",
                "area-wall-reinf.shear",
                One,
                "shear rebar material is not used: wall shear stays elastic in OSAB",
            )
            .warn(),
            K::drop("WALLDESIGNTYPE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("CLEARCOVER", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("STARTZONESIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("ENDZONESIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("FLEXSBARSIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("FLEXSNUMBARS", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("FLEXCBARSIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("FLEXCSPACING", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("FLEXEBARSIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("FLEXENUMBARS", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARSBARSIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARSSPACING", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARSCONFINED", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARCBARSIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARCSPACING", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARCCONFINED", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEAREBARSIZE", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARESPACING", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
            K::drop("SHEARECONFINED", "area-wall-reinf.specified", One, SPECIFIED_WALL_LAYOUT).warn(),
        ],
    ),
    kw(
        "AREA HINGE ASSIGNMENTS",
        "HINGEAREAASSIGN",
        "area-hinge-assign",
        Positional::Free,
        &[
            text("WALLPM3OPTION", "area-hinge.pm3").with(&[V::map("Fiber")]),
            text("HINGEPROP", "area-hinge.prop"),
            K::ignore(
                "SAVEINDIVFIBER",
                "area-hinge.save-indiv-fiber",
                One,
                "per-fiber history flag: OSAB stores wall fiber extremes in envelopes automatically",
            ),
            K::ignore(
                "AUTOHINGETYPE",
                "area-hinge.auto-type",
                One,
                "auto hinge code reference: OSAB uses the wall reinforcement and material curves directly",
            ),
            K::ignore(
                "TABLEITEM",
                "area-hinge.table-item",
                One,
                "auto hinge table reference: OSAB uses the wall reinforcement and material curves directly",
            ),
            K::ignore(
                "WALLACCEPTANCE",
                "area-hinge.acceptance",
                One,
                "wall acceptance label: OSAB checks material strain limits directly",
            ),
        ],
    ),
    kw(
        "LOAD PATTERNS",
        "LOADPATTERN",
        "pattern",
        Positional::Free,
        &[
            text("TYPE", "pattern.type").with(&[
                V::map("Dead"),
                V::map("Super Dead"),
                V::map("Live"),
                V::map("Reducible Live"),
                V::map("Roof Live"),
                V::map("Snow"),
                V::map("Seismic"),
                V::map("Wind"),
                V::map("Temperature"),
                V::map("Notional"),
                V::map("Other"),
            ]),
            number("SELFWEIGHT", "pattern.self-weight", D::None),
            // A notional pattern: the ratio of another pattern's gravity loads, along X or Y.
            text("NOTIONALLOAD", "pattern.notional"),
            number("NOTIONALFACTOR", "pattern.notional", D::None),
            text("NOTIONALDIR", "pattern.notional").with(&[V::map("X"), V::map("Y")]),
        ],
    ),
    // `SEISMIC "p" "<code>" ...`: the keys of ASCE 7-16 (another code's records are left out whole).
    kw(
        "LOAD PATTERNS",
        "SEISMIC",
        "pattern.seismic",
        Positional::Free,
        &[
            text("DIR", "pattern.seismic.dir"),
            number("ECC", "pattern.seismic.values", D::None),
            // `SEISMIC "p" ECCOVERWRITE "story" "diaphragm" e` (a length).
            K::map("ECCOVERWRITE", "pattern.seismic.overwrite", Many, Some(D::Length)),
            text("TOPSTORY", "pattern.seismic.stories"),
            text("BOTTOMSTORY", "pattern.seismic.stories"),
            // The period: from the modes (`PROGCALC`), approximate (`APPROXIMATE`, Ct and x by CTTYPE) or the
            // user's (`USER` with `USERT t`, seconds).
            text("PERIODTYPE", "pattern.seismic.period").with(&[
                V::map("PROGCALC"),
                V::map("APPROXIMATE"),
                V::map("USER"),
            ]),
            number("CTTYPE", "pattern.seismic.period", D::None),
            number("USERT", "pattern.seismic.period", D::None),
            // User seismic loads: `SEISMIC "p" "User Loads"` then rows `SEISMIC "p" USERLOAD SET n "story"
            // "diaphragm" FX FY MZ` with `ECC e` (at the centre of mass) or `XLOC x YLOC y`.
            K::map("USERLOAD", "pattern.seismic.user", Zero, None),
            // `SET 1 "story" "diaphragm"`: the set number is written bare here (quoted in WIND rows).
            K::map("SET", "pattern.seismic.user", Many, Some(D::None)),
            number("FX", "pattern.seismic.user", D::Force),
            number("FY", "pattern.seismic.user", D::Force),
            number("MZ", "pattern.seismic.user", D::Moment),
            number("XLOC", "pattern.seismic.user", D::Length),
            number("YLOC", "pattern.seismic.user", D::Length),
            number("R", "pattern.seismic.values", D::None),
            number("OMEGA", "pattern.seismic.values", D::None),
            number("CD", "pattern.seismic.values", D::None),
            number("I", "pattern.seismic.values", D::None),
            number("Ss", "pattern.seismic.values", D::None),
            number("S1", "pattern.seismic.values", D::None),
            // Seconds: no unit conversion.
            number("TL", "pattern.seismic.values", D::None),
            // A to E (ASCE 7-16), `DEFAULT` or a class (ASCE 7-22: no effect, SDS and SD1 are given), S1 to S5
            // (KDS 41 17 00).
            text("SITECLASS", "pattern.seismic.site").with(&[
                V::map("A"),
                V::map("B"),
                V::map("C"),
                V::map("D"),
                V::map("E"),
                V::map("DEFAULT"),
                V::map("S1"),
                V::map("S2"),
                V::map("S3"),
                V::map("S4"),
                V::map("S5"),
            ]),
            // ASCE 7-22 and KDS 41 17 00: the method (2: SDS and
            // SD1 given; 1: the spectrum function `RSFUNC`), SDS and SD1; KDS's seismic zone, deep stiff site
            // (`SWAVE`) and `S` (the zone's S is used: the program ignores the S written with a zone).
            text("METHODTYPE", "pattern.seismic.method").with(&[V::map("1"), V::map("2")]),
            text("RSFUNC", "pattern.seismic.method"),
            number("Sds", "pattern.seismic.values", D::None),
            number("Sd1", "pattern.seismic.values", D::None),
            text("ZONE", "pattern.seismic.site").with(&[V::map("I"), V::map("II"), V::map("USER")]),
            text("SWAVE", "pattern.seismic.site").with(&[V::map("YES"), V::map("NO")]),
            number("S", "pattern.seismic.site", D::None),
        ],
    ),
    // `WIND "p" "User Loads" REVERSIBLE "Yes"` and its rows `WIND "p" "USERLOAD" SET "n" "story" "diaph" FX FY
    // MZ XLOC YLOC`; `WIND "p" "ASCE 7-16" | "ASCE 7-22" EXPOSUREFROM ...`;
    // other codes' records are left out whole.
    kw(
        "LOAD PATTERNS",
        "WIND",
        "pattern.wind",
        Positional::Free,
        &[
            text("REVERSIBLE", "pattern.wind.reversible"),
            K::map("SET", "pattern.wind.user", Many, None),
            number("FX", "pattern.wind.user", D::Force),
            number("FY", "pattern.wind.user", D::Force),
            number("MZ", "pattern.wind.user", D::Moment),
            number("XLOC", "pattern.wind.user", D::Length),
            number("YLOC", "pattern.wind.user", D::Length),
            text("EXPOSUREFROM", "pattern.wind.asce")
                .with(&[
                    V::map("DIAPHRAGMS"),
                    V::map("AREAS"),
                    V::map("FRAMES"),
                    V::map("AREASANDFRAMES"),
                ]),
            // `USERCP "No"`, or the coefficients themselves.
            text("USERCP", "pattern.wind.asce").with(&[V::map("No")]),
            number("WINDWARDCP", "pattern.wind.asce", D::None),
            number("LEEWARDCP", "pattern.wind.asce", D::None),
            text("TOPSTORY", "pattern.wind.asce"),
            text("BOTTOMSTORY", "pattern.wind.asce"),
            number("PARAPETHEIGHT", "pattern.wind.asce", D::Length),
            // Miles per hour whatever the file's units.
            number("SPEED", "pattern.wind.asce", D::None),
            // A: KDS 41 12 00 only.
            text("EXPOSURE", "pattern.wind.asce").with(&[
                V::map("A"),
                V::map("B"),
                V::map("C"),
                V::map("D"),
            ]),
            number("KE", "pattern.wind.asce", D::None),
            number("KZT", "pattern.wind.asce", D::None),
            number("GUSTFACTOR", "pattern.wind.asce", D::None),
            number("KD", "pattern.wind.asce", D::None),
            // A number (ASCE 7-16: 1 to 4; ASCE 7-22: 1 to 12) or `ALL`, read as text.
            K::map("CASE", "pattern.wind.asce", One, Some(D::None)),
            number("E1", "pattern.wind.asce", D::None),
            number("E2", "pattern.wind.asce", D::None),
            // KDS 41 12 00:2022: the
            // wind along X or Y; the general (`G`) or simplified (`S`) procedure, rigid (`R`) or flexible (`F`), a
            // low to mid-rise (`M`) or high-rise (`H`) building with its across-wind and torsion settings and scale
            // factors, beta and GD from the program (`P`) or the user (`U`, `GDUSER`; the program writes no beta
            // value); V0 in m/s whatever the file's units, Iw, Kd, Kzt; Ce (the simplified procedure's, the list's
            // position); the damping ratios (along-wind, across-wind and torsion `DRG1` to `DRG3`; `DRA1` to `DRA3`
            // for the peak acceleration, not used); the height and widths (`RHT`, `XWIDTH` across the wind,
            // `YWIDTH`: the user's where they differ from OSAB's own).
            text("DIRECTION", "pattern.wind.kds"),
            text("METHODS", "pattern.wind.kds"),
            text("SRGIDITY", "pattern.wind.kds"),
            text("BLDGCLASS", "pattern.wind.kds"),
            text("CONSIDERACROSSWIND", "pattern.wind.kds"),
            text("CONSIDERTORSIONWIND", "pattern.wind.kds"),
            text("BETASOURCE", "pattern.wind.kds"),
            text("GDSOURCE", "pattern.wind.kds"),
            // *Calculate Wind Load Response* (the wind response for serviceability, 5.14).
            text("WINDRESPONSE", "pattern.wind.kds"),
            number("V0", "pattern.wind.kds", D::None),
            number("CE", "pattern.wind.kds", D::None),
            number("IW", "pattern.wind.kds", D::None),
            number("DRG1", "pattern.wind.kds", D::None),
            number("DRG2", "pattern.wind.kds", D::None),
            number("DRG3", "pattern.wind.kds", D::None),
            number("DRA1", "pattern.wind.kds", D::None),
            number("DRA2", "pattern.wind.kds", D::None),
            number("DRA3", "pattern.wind.kds", D::None),
            // The solid / gross area ratio of exposure from frames.
            number("SGRATIO", "pattern.wind.kds", D::None),
            number("RHT", "pattern.wind.kds", D::Length),
            number("XWIDTH", "pattern.wind.kds", D::Length),
            number("YWIDTH", "pattern.wind.kds", D::Length),
            // The user's height and widths (`RHUSER`, `XWUSER`, `YWUSER`), GD and beta.
            number("RHUSER", "pattern.wind.kds", D::Length),
            number("XWUSER", "pattern.wind.kds", D::Length),
            number("YWUSER", "pattern.wind.kds", D::Length),
            number("SFD", "pattern.wind.kds", D::None),
            number("SFL", "pattern.wind.kds", D::None),
            number("SFT", "pattern.wind.kds", D::None),
            number("GDUSER", "pattern.wind.kds", D::None),
            number("NOXUSER", "pattern.wind.kds", D::None),
            number("NOYUSER", "pattern.wind.kds", D::None),
            number("BETAUSER", "pattern.wind.kds", D::None),
        ],
    ),
    // `WINDEXPOSURE "p" "SET" "1" ANGLE a`: a code wind pattern's angle; `WINDEXPOSURE "p" ANGLE a` with user wind
    // loads (which do not use it). User exposure widths follow on the record (`STORY "s" DIAPH "d" WIDTH w DEPTH d
    // XLOC x YLOC y`): the program writes one of them,
    // so such a pattern's automatic loads are left out.
    kw(
        "LOAD PATTERNS",
        "WINDEXPOSURE",
        "pattern.wind.exposure",
        Positional::Free,
        &[
            number("ANGLE", "pattern.wind.exposure", D::None),
            text("STORY", "pattern.wind.widths"),
            text("DIAPH", "pattern.wind.widths"),
            number("WIDTH", "pattern.wind.widths", D::Length),
            number("DEPTH", "pattern.wind.widths", D::Length),
            number("XLOC", "pattern.wind.widths", D::Length),
            number("YLOC", "pattern.wind.widths", D::Length),
        ],
    ),
    kw(
        "POINT OBJECT LOADS",
        "POINTLOAD",
        "point-load",
        Positional::Free,
        &[
            text("TYPE", "point-load.type").with(&[
                V::map("FORCE"),
                V::drop(
                    "DISPL",
                    "point-load.displacement",
                    "ground displacements are not analysed: the load is left out",
                ),
            ]),
            text("LC", "point-load.pattern"),
            number("FX", "point-load.values", D::Force),
            number("FY", "point-load.values", D::Force),
            number("FZ", "point-load.values", D::Force),
            number("MX", "point-load.values", D::Moment),
            number("MY", "point-load.values", D::Moment),
            number("MZ", "point-load.values", D::Moment),
        ],
    ),
    kw(
        "FRAME OBJECT LOADS",
        "LINELOAD",
        "line-load",
        Positional::Free,
        &[
            text("TYPE", "line-load.type").with(&[
                V::map("UNIFF"),
                V::map("TRAPF"),
                V::map("POINTF"),
                V::drop("UNIFM", "line-load.moment", MOMENT_LOAD),
                V::drop("TRAPM", "line-load.moment", MOMENT_LOAD),
                V::drop("POINTM", "line-load.moment", MOMENT_LOAD),
                V::drop("TEMP", "load.temperature", TEMPERATURE),
            ]),
            text("DIR", "line-load.dir").with(LOAD_DIRS),
            text("LC", "line-load.pattern"),
            // FVAL is a force per length (UNIFF) or a force (POINTF): the handler converts it by TYPE.
            number("FVAL", "line-load.values", D::LineForce),
            number("FSTART", "line-load.values", D::LineForce),
            number("FEND", "line-load.values", D::LineForce),
            number("RDSTART", "line-load.values", D::None),
            number("RDEND", "line-load.values", D::None),
            number("RDIST", "line-load.values", D::None),
        ],
    ),
    kw(
        "SHELL OBJECT LOADS",
        "AREALOAD",
        "area-load",
        Positional::Free,
        &[
            // UNIFLOADSET: the set's name follows as a value of its own (`TYPE "UNIFLOADSET" "SET1"`).
            text("TYPE", "area-load.type").with(&[
                V::map("UNIFF"),
                V::map("UNIFLOADSET"),
                V::map("WINDPRESS"),
                V::drop("TEMP", "load.temperature", TEMPERATURE),
            ]),
            text("DIR", "area-load.dir").with(LOAD_DIRS),
            text("LC", "area-load.pattern"),
            number("FVAL", "area-load.values", D::Pressure),
            // Wind pressure coefficients (code wind with exposure from areas): `TYPE "WINDPRESS" WINDWARD "YES"
            // LC "p" CP c`.
            text("WINDWARD", "area-load.wind").with(&[V::map("YES"), V::map("NO")]),
            number("CP", "area-load.wind", D::None),
        ],
    ),
    kw(
        "SHELL UNIFORM LOAD SETS",
        "SHELLUNIFORMLOADSET",
        "load-set",
        Positional::Free,
        &[
            text("LOADPAT", "load-set.pattern"),
            number("VALUE", "load-set.value", D::Pressure),
        ],
    ),
    kw(
        "ANALYSIS OPTIONS",
        "ACTIVEDOF",
        "options.active-dof",
        Positional::Free,
        &[],
    ),
    kw(
        "ANALYSIS OPTIONS",
        "AUTOMESHOPTIONS",
        "options.mesh",
        Positional::Free,
        &[
            text("MESHTYPE", "options.mesh").with(&[V::map("GENERAL"), V::map("RECTANGULAR")]),
            number("FLOORMESHMAXSIZE", "options.mesh", D::Length),
            number("WALLMESHMAXSIZE", "options.mesh", D::Length),
            // Written from version 23.3.2 on, "Yes" in every file seen (files of 23.3.1 do not have them).
            text("LOCALIZEDFLOORMESHING", "options.mesh")
                .with(&[V::map("Yes"), V::later("No", "options.mesh.other", "G3")]),
            text("FLOORMESHMERGEJOINTS", "options.mesh")
                .with(&[V::map("Yes"), V::later("No", "options.mesh.other", "G3")]),
        ],
    ),
    kw(
        "ANALYSIS OPTIONS",
        "MODELHINGESINLINKS",
        "options.hinges",
        Positional::Free,
        &[
            text("HINGEDAMPINGOPTION", "options.hinges.damping").with(&[
                V::map("KO"),
                V::map("K0"),
                V::drop(
                    "KT",
                    "options.hinges.damping",
                    "moment hinges use initial segment stiffness; fiber-frame hinges use tangent stiffness",
                )
                .warn(),
                V::drop(
                    "Mixed",
                    "options.hinges.damping",
                    "mixed damping is unavailable: moment hinges use initial segment stiffness; fiber-frame hinges use tangent stiffness",
                )
                .warn(),
            ]),
            number("HINGEDAMPINGFO", "options.hinges.damping", D::None),
        ],
    ),
    kw(
        "ANALYSIS OPTIONS",
        "PDELTA",
        "options.p-delta",
        Positional::Free,
        &[
            // From the mass: `NONITERATIVE`.
            text("METHOD", "options.p-delta").with(&[
                V::map("NONE"),
                V::map("ITERATIVE"),
                V::map("NONITERATIVE"),
            ]),
            K::ignore(
                "TOL",
                "options.p-delta.tol",
                One,
                "a convergence tolerance: OSAB iterates to 1e-4 of the loads",
            ),
            text("LOAD", "options.p-delta.loads"),
            number("FACTOR", "options.p-delta.loads", D::None),
        ],
    ),
    kw(
        "MASS SOURCE",
        "MASSSOURCE",
        "mass-source",
        Positional::Free,
        &[
            text("INCLUDEELEMENTS", "mass-source.flags"),
            text("INCLUDEADDEDMASS", "mass-source.flags"),
            text("INCLUDELOADS", "mass-source.flags"),
            K::ignore(
                "MOVERATIOX",
                "mass-source.move-ratio",
                One,
                "part of moving the mass centre, which is reported",
            ),
            K::ignore(
                "MOVERATIOY",
                "mass-source.move-ratio",
                One,
                "part of moving the mass centre, which is reported",
            ),
            text("INCLUDEMOVE", "mass-source.flags").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "mass-source.move",
                    "moving the mass centre is not done: masses stay where they are",
                ),
            ]),
            text("INCLUDELATERALMASS", "mass-source.flags").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "mass-source.vertical-only",
                    "vertical mass only is not done: lateral mass used as well",
                ),
            ]),
            text("INCLUDEVERTICALMASS", "mass-source.flags"),
            text("LUMPATSTORIES", "mass-source.flags"),
            text("ISDEFAULT", "mass-source.flags"),
        ],
    ),
    kw(
        "MASS SOURCE",
        "MASSSOURCELOAD",
        "mass-source.load",
        Positional::Free,
        &[],
    ),
    kw(
        "ANALYSIS MODEL INFORMATION",
        "ANALYSISMODELINFO",
        "analysis-model",
        Positional::Free,
        &[
            text("STRUCTUREOPTION", "analysis-model.option").with(&[
                V::map("All"),
                V::drop(
                    "Lateral Only",
                    "analysis-model.partial",
                    "a part of the structure only is not analysed: the whole structure used",
                ),
                V::drop(
                    "Vertical Only",
                    "analysis-model.partial",
                    "a part of the structure only is not analysed: the whole structure used",
                ),
            ]),
            text("EXCLUDEHINGES", "analysis-model.option").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "analysis-model.exclude-hinges",
                    "excluding hinges for the analysis is not done: OSAB runs the model's hinges",
                )
                .warn(),
            ]),
            text("EXCLUDELINKNONLINEARITIES", "analysis-model.option").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "analysis-model.exclude-link-nonlinearities",
                    "excluding link nonlinearities for the analysis is not done: OSAB runs nonlinear links",
                )
                .warn(),
            ]),
            text("REPLACESECONDARYBEAMS", "analysis-model.option").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "analysis-model.replace",
                    "replacing objects for the analysis is not done: the objects as drawn used",
                ),
            ]),
            text("MODELCONCRETEFLOORSASMEMBRANES", "analysis-model.option").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "analysis-model.replace",
                    "replacing objects for the analysis is not done: the objects as drawn used",
                ),
            ]),
            text("REPLACEFLATSLABBENDINGSTIFFNESS", "analysis-model.option").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "analysis-model.replace",
                    "replacing objects for the analysis is not done: the objects as drawn used",
                ),
            ]),
            K::ignore("GUID", "analysis-model.guid", One, "an identifier"),
            text("ISACTIVEANALYSISMODEL", "analysis-model.option"),
        ],
    ),
    kw(
        "FUNCTIONS",
        "FUNCTION",
        "function",
        Positional::Free,
        &[
            text("FUNCTYPE", "function.type").with(&[
                V::map("SPECTRUM"),
                V::map("HISTORY"),
                V::ignore("POWERSPECDENSITY", "function.other", OTHER_FUNCTION),
                V::ignore("STEADYSTATE", "function.other", OTHER_FUNCTION),
            ]),
            text("HISTTYPE", "function.history").with(&[V::map("USER"), V::map("FILE")]),
            number("HEADERLINES", "function.history.file", D::None),
            number("TIMEINT", "function.history.file", D::None),
            text("FORMAT", "function.history.file"),
            number("PREFIXCHARS", "function.history.file", D::None),
            number("POINTSPERLINE", "function.history.file", D::None),
            K::ignore("PSDTYPE", "function.other", One, OTHER_FUNCTION),
            K::ignore("SSTYPE", "function.other", One, OTHER_FUNCTION),
            K::ignore("FREQUNIT", "function.other", One, OTHER_FUNCTION),
            number("DAMPRATIO", "function.spectrum", D::None),
            // ASCE 7-16: `SPECTYPE "ASCE716" SS s S1 s1 TL t SITECLASS D` (the site class unquoted).
            // ASCE 7-22: `SPECTYPE "ASCE722" DIRECTION "Horizontal"
            // SPECTRUMTYPE "1" SDS s SD1 s TL t SITECLASS D` (type "2": SMS, SM1). KDS 41 17 00:2022: `SPECTYPE
            // "KOREAN KDS 41 17 00 : 2022" ZONE I S s SWAVE NO SITECLASS S4 TL t`. Other
            // code spectra are unknown values and the function is held (its cases left out).
            text("SPECTYPE", "function.spectrum").with(&[
                V::map("USER"),
                V::map("ASCE716"),
                V::map("ASCE722"),
                V::map("KOREAN KDS 41 17 00 : 2022"),
            ]),
            number("SS", "function.spectrum.asce716", D::None),
            number("S1", "function.spectrum.asce716", D::None),
            number("TL", "function.spectrum.asce716", D::None),
            text("SITECLASS", "function.spectrum.asce716").with(&[
                V::map("A"),
                V::map("B"),
                V::map("BC"),
                V::map("C"),
                V::map("CD"),
                V::map("D"),
                V::map("DE"),
                V::map("E"),
                V::map("S1"),
                V::map("S2"),
                V::map("S3"),
                V::map("S4"),
                V::map("S5"),
            ]),
            text("DIRECTION", "function.spectrum.asce722").with(&[
                V::map("Horizontal"),
                V::later(
                    "Vertical",
                    "function.spectrum.vertical",
                    "the ASCE 7-22 vertical spectrum: the function is held, its cases left out",
                ),
            ]),
            text("SPECTRUMTYPE", "function.spectrum.asce722").with(&[V::map("1"), V::map("2")]),
            number("SDS", "function.spectrum.asce722", D::None),
            number("SD1", "function.spectrum.asce722", D::None),
            number("SMS", "function.spectrum.asce722", D::None),
            number("SM1", "function.spectrum.asce722", D::None),
            text("ZONE", "function.spectrum.kds").with(&[V::map("I"), V::map("II"), V::map("USER")]),
            number("S", "function.spectrum.kds", D::None),
            text("SWAVE", "function.spectrum.kds").with(&[V::map("YES"), V::map("NO")]),
            // A spectrum read from a file the text only names (its points from the extra file).
            text("FILE", "function.spectrum.file"),
            text("DATATYPE", "function.spectrum.file"),
            // Period and value pairs, one quoted list; several records add up.
            text("TIMEVAL", "function.spectrum"),
        ],
    ),
    kw(
        "LOAD CASES",
        "LOADCASE",
        "case",
        Positional::Free,
        &[
            text("TYPE", "case.type").with(&[
                V::map("Linear Static"),
                V::map("Modal - Eigen"),
                V::map("Modal - Ritz"),
                V::map("Response Spectrum"),
                V::map("Nonlinear Static"),
                V::map("Nonlinear Static Staged Construction"),
                V::map("Nonlinear Staged Construction"),
                V::map("Linear Modal History"),
                V::map("Buckling"),
                V::map("Linear Direct Integration History"),
                V::map("Nonlinear Direct Integration History"),
                V::map("Nonlinear Modal History (FNA)"),
            ]),
            // NONE and PRESET are reserved; another value names the preceding nonlinear case.
            text("INITCOND", "case.initial").with(&[V::map("NONE"), V::map("PRESET")]),
            text("LOADPAT", "case.loads"),
            // Pattern scales are dimensionless. Ground acceleration scales are length per second squared.
            number("SF", "case.loads", D::None),
            // A Ritz starting acceleration (UX to RZ, global) or a response spectrum direction (U1, U2); in a
            // linear static case it is reported (`case.accel.static`). The vertical spectrum direction's
            // spelling is in no file seen yet.
            text("ACCEL", "case.accel").with(&[
                V::map("UX"),
                V::map("UY"),
                V::map("UZ"),
                V::map("RX"),
                V::map("RY"),
                V::map("RZ"),
                V::map("U1"),
                V::map("U2"),
                // Vertical.
                V::map("U3"),
            ]),
            // A spectrum load's angle about Z (`ANGLE a` after its SF).
            number("ANGLE", "case.spectrum", D::Angle),
            text("MASSSOURCE", "case.mass-source"),
            // The case's geometry.
            text("NLGEOMTYPE", "case.geometry").with(&[
                V::map("None"),
                V::map("PDelta"),
                V::map("LargeDispl"),
            ]),
            // A nonlinear static case's cracked option.
            text("FLOORCRACKTYPE", "case.cracked").with(&[
                V::map("Short Term"),
                V::map("None"),
                V::drop(
                    "Long Term",
                    "case.cracked.long-term",
                    "long-term cracking (creep and shrinkage): the case is the linear sum of its loads",
                ),
            ]),
            text("CONVCHECKTYPE", "case.cracked").with(&[
                V::map("SRSS of Vert Disp"),
                V::map("Max of Vert Disp"),
            ]),
            number("FLOORCRACKRELDISPLTOL", "case.cracked", D::None),
            number("FLOORCRACKMAXITER", "case.cracked", D::None),
            // The static case handler reads these as a group under displacement control.
            K::ignore("LOADCONTROL", "case.nonlinear.solution", One, NONLINEAR_SOLUTION)
                .with(&[V::map("Displacement")]),
            K::ignore("DISPLTYPE", "case.nonlinear.solution", One, NONLINEAR_SOLUTION)
                .with(&[V::map("Monitored"), V::map("Conjugate")]),
            K::ignore("MONITOREDDISPL", "case.nonlinear.solution", One, NONLINEAR_SOLUTION)
                .with(&[V::map("Joint")]),
            K::ignore("DISPLMAG", "case.nonlinear.solution", One, NONLINEAR_SOLUTION),
            K::ignore("DOF", "case.nonlinear.solution", One, NONLINEAR_SOLUTION)
                .with(&[V::map("U1"), V::map("U2"), V::map("U3")]),
            K::ignore("JOINT", "case.nonlinear.solution", Many, NONLINEAR_SOLUTION),
            K::ignore("RESULTSSAVED", "case.nonlinear.saved-states", One, NONLINEAR_SOLUTION)
                .with(&[V::map("Multiple")]),
            K::ignore("SOLUTIONSCHEME", "case.nonlinear.solution", One, NONLINEAR_SOLUTION),
            K::ignore("MAXTOTALSTEPS", "case.nonlinear.steps", One, NONLINEAR_SOLUTION),
            K::ignore("MAXNULLSTEPS", "case.nonlinear.steps", One, NONLINEAR_SOLUTION),
            K::ignore("MAXEVENTSPERSTEP", "case.nonlinear.events", One, NONLINEAR_SOLUTION),
            K::ignore("EVENTLUMPTOL", "case.nonlinear.events", One, NONLINEAR_SOLUTION),
            K::ignore("MAXITERCS", "case.nonlinear.iterations", One, NONLINEAR_SOLUTION),
            K::ignore("MAXITERNR", "case.nonlinear.iterations", One, NONLINEAR_SOLUTION),
            K::ignore("USELINESEARCH", "case.nonlinear.iterations", One, NONLINEAR_SOLUTION),
            K::ignore(
                "LINESEARCHMAXITER",
                "case.nonlinear.iterations",
                One,
                NONLINEAR_SOLUTION,
            ),
            K::ignore(
                "LINESEARCHTOL",
                "case.nonlinear.iterations",
                One,
                NONLINEAR_SOLUTION,
            ),
            K::ignore(
                "LINESEARCHSTEPFACT",
                "case.nonlinear.iterations",
                One,
                NONLINEAR_SOLUTION,
            ),
            K::ignore("ITERCONVTOL", "case.nonlinear.tolerances", One, NONLINEAR_SOLUTION),
            K::ignore("MINSAVED", "case.nonlinear.saved-states", One, NONLINEAR_SOLUTION),
            K::ignore("MAXSAVED", "case.nonlinear.saved-states", One, NONLINEAR_SOLUTION),
            K::ignore("POSITIVEONLY", "case.nonlinear.saved-states", One, NONLINEAR_SOLUTION),
            // Staged construction records (`LOADCASE "x" STAGE "s" ...`).
            text("STAGE", "case.staged"),
            number("DURATION", "case.staged", D::None),
            text("PROVIDEOUTPUT", "case.staged").with(&[V::map("Yes"), V::map("No")]),
            K::ignore(
                "USERCOMMENT",
                "case.staged.comment",
                One,
                "a stage comment: no effect on the analysis",
            ),
            text("OPERATION", "case.staged"),
            text("OBJECTTYPE", "case.staged"),
            text("OBJECTNAME", "case.staged"),
            number("AGE", "case.staged", D::None),
            text("SECTIONTYPE", "case.staged"),
            text("SECTIONNAME", "case.staged"),
            text("LOADTYPE", "case.staged"),
            text("LOADNAME", "case.staged"),
            text("RESULTSSAVEDSTAGED", "case.staged").with(&[
                V::map("FinalStageEnd"),
                V::map("EachStageEnd"),
                V::map("StartAndEndEachStage"),
                V::map("TwoOrMoreTimesEachStage"),
            ]),
            number("MINSTEPSINSTANTANEOUS", "case.staged", D::None),
            number("MAXSTEPSTIMEDEPENDENT", "case.staged", D::None),
            text("TIMEDEPMATPROP", "case.staged").with(&[V::map("No"), V::map("Yes")]),
            number("MAXMODES", "case.modal", D::None),
            K::ignore(
                "MINMODES",
                "case.modal.min",
                One,
                "a lower bound on the modes: no effect, OSAB finds the modes asked for",
            ),
            number("EIGENSHIFTFREQ", "case.modal", D::None),
            number("EIGENCUTOFF", "case.modal", D::None),
            K::ignore(
                "EIGENTOL",
                "case.modal.tolerance",
                One,
                "a convergence tolerance: OSAB solves the modes to its own",
            ),
            number("MAXCYC", "case.ritz", D::None),
            K::ignore(
                "TARGETPAR",
                "case.ritz.target",
                One,
                "a target participation: it does not stop the vectors",
            ),
            K::ignore(
                "LINK",
                "case.ritz.link",
                Many,
                "link starting vectors: not used in OSAB",
            ),
            text("MODALCASE", "case.spectrum"),
            text("FUNC", "case.spectrum"),
            // Missing: CQC.
            text("MODECOMBO", "case.spectrum").with(&[V::map("SRSS"), V::map("ABS")]),
            // Missing: SRSS; `DIRSF` (missing: 1) is the factor of the absolute rule.
            text("DIRCOMBO", "case.spectrum.directions").with(&[
                V::map("SRSS"),
                V::map("ABS"),
                V::map("CQC3"),
            ]),
            number("DIRSF", "case.spectrum.directions", D::None),
            number("CONSTDAMP", "case.spectrum", D::None),
            text("MODALDAMPTYPE", "case.modal-damping").with(&[
                V::map("None"),
                V::map("Constant"),
                V::map("InterpolatedPeriod"),
                V::map("InterpolatedFrequency"),
                V::map("ProportionalDirect"),
                V::map("ProportionalPeriod"),
                V::map("ProportionalFrequency"),
            ]),
            text("CONSIDERMAXMODALFREQ", "case.history.damping").with(&[
                V::map("No"),
                V::map("Yes"),
            ]),
            number("MAXCONSIDEREDMODALFREQ", "case.history.damping", D::None),
            text("PRODAMPTYPE", "case.history.rayleigh").with(&[
                V::map("Direct"),
                V::map("Period"),
                V::map("Frequency"),
            ]),
            text("SPECIFYBYRATIO", "case.history.rayleigh").with(&[
                V::map("No"),
                V::map("Yes"),
            ]),
            number("MODEFORRATIO", "case.history.rayleigh", D::None),
            text("TIMEINTTYPE", "case.history.integration").with(&[
                V::map("Newmark"),
                V::map("HilberHughesTaylor"),
                V::drop(
                    "Wilson",
                    "case.history.integration.other",
                    "Wilson integration is not supported; Newmark average acceleration used",
                )
                .warn(),
                V::drop(
                    "Collocation",
                    "case.history.integration.other",
                    "Collocation integration is not supported; Newmark average acceleration used",
                )
                .warn(),
                V::drop(
                    "ChungHulbert",
                    "case.history.integration.other",
                    "Chung-Hulbert integration is not supported; Newmark average acceleration used",
                )
                .warn(),
            ]),
            number("GAMMA", "case.history.integration", D::None),
            number("BETA", "case.history.integration", D::None),
            number("ALPHA", "case.history.integration", D::None),
            K::ignore(
                "THETA",
                "case.history.integration.other-param",
                One,
                "parameter of an unsupported integration scheme",
            ),
            K::ignore(
                "ALPHAM",
                "case.history.integration.other-param",
                One,
                "parameter of an unsupported integration scheme",
            ),
            number("MAXSUBSTEPSIZE", "case.history.substeps", D::None),
            number("MINSUBSTEPSIZE", "case.history.substeps", D::None),
            number("FORCECONVTOL", "case.history.substeps", D::None),
            K::ignore(
                "ENERGYCONVTOL",
                "case.history.fast.iter",
                One,
                "OSAB checks the middle of each substep instead",
            ),
            K::ignore(
                "MINFORCEITERS",
                "case.history.fast.iter",
                One,
                "OSAB checks the middle of each substep instead",
            ),
            K::ignore(
                "MAXFORCEITERS",
                "case.history.fast.iter",
                One,
                "OSAB checks the middle of each substep instead",
            ),
            K::ignore(
                "CONVFACT",
                "case.history.fast.iter",
                One,
                "OSAB checks the middle of each substep instead",
            ),
            number("ECCENRATIOTYPICAL", "case.spectrum", D::None),
            number("TIMEFACT", "case.history.load", D::None),
            number("ARRIVALTIME", "case.history.load", D::None),
            text("MOTIONTYPE", "case.history.start").with(&[V::map("Periodic")]),
            number("NUMBEROUTPUTSTEPS", "case.history.grid", D::None),
            number("OUTPUTSTEPSIZE", "case.history.grid", D::None),
            number("INTERPOLATEDPERIOD", "case.history.damping", D::None),
            number("INTERPOLATEDFREQUENCY", "case.history.damping", D::None),
            number("INTERPOLATEDDAMPING", "case.history.damping", D::None),
            number("MASSCOEFF", "case.history.damping", D::None),
            number("STIFFCOEFF", "case.history.damping", D::None),
            number("T1", "case.history.damping", D::None),
            number("T2", "case.history.damping", D::None),
            number("F1", "case.history.damping", D::None),
            number("F2", "case.history.damping", D::None),
            number("DAMP1", "case.history.damping", D::None),
            number("DAMP2", "case.history.damping", D::None),
            number("MODALOVERRIDEMODE", "case.history.damping", D::None),
            number("MODALOVERRIDEDAMPING", "case.history.damping", D::None),
            number("NUMBUCKLINGMODES", "case.buckling", D::None),
        ],
    ),
    kw(
        "LOAD COMBINATIONS",
        "COMBO",
        "combo",
        Positional::Free,
        &[
            text("TYPE", "combo.type").with(&[
                V::map("Linear Add"),
                V::map("Envelope"),
                V::map("SRSS"),
                V::drop(
                    "Absolute Add",
                    "combo.type.other",
                    "absolute and range combinations are not done: the combination is left out",
                ),
                V::drop(
                    "Range Add",
                    "combo.type.other",
                    "absolute and range combinations are not done: the combination is left out",
                ),
            ]),
            text("LOADCASE", "combo.items"),
            text("LOADCOMBO", "combo.items"),
            // One mode of a modal case (`LOADCASE "MODAL" MODENUMBER 1`).
            K::drop(
                "MODENUMBER",
                "combo.mode",
                One,
                "a mode shape in a combination is not done: the combination is left out",
            ),
            number("SF", "combo.items", D::None),
            // Design combinations: read by the cracked set-up (its designed bars), no effect on the analysis.
            K::ignore("DESIGN", "combo.design", One, "design combinations: read by the cracked set-up"),
            K::ignore("COMBOTYPE", "combo.design", One, "design combinations: read by the cracked set-up"),
        ],
    ),
    kw(
        "AUTO CONSTRUCTION SEQUENCE CASE",
        "AUTOCONSTRUCTIONCASE",
        "case.auto-construction",
        Positional::Free,
        &[
            text("NAME", "case.auto-construction"),
            text("NLGEOMTYPE", "case.auto-construction.geometry")
                .with(&[V::map("None"), V::map("PDelta"), V::map("LargeDispl")]),
            text("EXCLUDEDGROUP", "case.auto-construction.excluded"),
            K::ignore(
                "USEINDESIGNCOMBOS",
                "case.auto-construction.combos",
                One,
                "the combinations of the text name the sequence already: no effect on the analysis",
            ),
            number("NUMBERSTORIES", "case.auto-construction", D::None),
            K::map("LOADPAT", "case.auto-construction", Many, Some(D::None)),
        ],
    ),
];

pub fn section(name: &str) -> Option<&'static SectionRule> {
    SECTIONS.iter().find(|s| s.name == name)
}

/// The place of a section in [`SECTIONS`] (the reading order); unknown sections go last.
pub fn rank(name: &str) -> usize {
    SECTIONS
        .iter()
        .position(|s| s.name == name)
        .unwrap_or(SECTIONS.len())
}

pub fn keyword(section: &str, keyword: &str) -> Option<&'static KeywordRule> {
    KEYWORDS
        .iter()
        .find(|k| k.section == section && k.keyword == keyword)
}

pub const LINK_LAW_DIRECTION: (&str, &str) = (
    "link-prop.law.direction",
    "gap and hook laws are supported on U1 only: the links using this property are left out",
);
pub const MULTILINEAR_DIRECTION: (&str, &str) = (
    "link-prop.multilinear.direction",
    "only U1 can have a multilinear law: the links using it are left out",
);
pub const MULTILINEAR_CURVE: (&str, &str) = (
    "link-prop.multilinear.curve",
    "the U1 law needs an unfixed direction and a finite, ordered curve through (0, 0): the links using it are left out",
);
pub const RAYLEIGH_PERIOD_RATIO: (&str, &str) = (
    "case.history.rayleigh.period-ratio",
    "Rayleigh frequency ratios on direct histories and period/frequency ratios on modal histories are not converted",
);
pub const HISTORY_TOLERANCE_DEFAULT: (&str, &str) = (
    "case.history.tolerance.default",
    "ITERCONVTOL omitted: OSAB uses 1e-5",
);
pub const MODAL_DAMPING_MAX_FREQ: (&str, &str) = (
    "case.history.damping.maxfreq",
    "modal damping frequency cap is supported on direct histories only: modal damping applies to all computed modes",
);
pub const HINGE_OVERWRITE_CONFLICT: (&str, &str) = (
    "hinge-overwrite.conflict",
    "frames sharing a bending hinge property have different negative-stiffness overwrites: first frame's overwrite kept",
);
pub const HINGE_LIMITS_ASYMMETRIC: (&str, &str) = (
    "hinge-prop.limits.asymmetric",
    "negative deformation limits differ from positive limits: OSAB uses the positive-side limit symmetrically",
);
pub const HINGE_CD_POINT: (&str, &str) = (
    "hinge-prop.cd-point",
    "CD/-CD backbone point with CDPOINTSEXPOSED not Yes: the hinge keeps its B-C-D-E points only",
);
pub const HISTORY_LINE_SEARCH_STEP_FACTOR: (&str, &str) = (
    "case.history.line-search.step-factor",
    "line search step factor (e.g. 1.618): OSAB uses secant/bisection line search without a step-factor multiplier",
);
pub const FUNCTION_HISTORY_FILE: (&str, &str) = (
    "function.history.file",
    "external time-history record file is referenced by path; supply the file beside the model before running",
);

/// Handler-emitted and definition-level rules promoted to `report.warnings` on nonlinear models
/// (in addition to any `KeyRule` or `ValueRule` flagged `.warn()` in `KEYWORDS`).
pub const WARN_EXTRA_RULES: &[&str] = &[
    "hinge-overwrite.conflict",
    "hinge-prop.limits.asymmetric",
    "hinge-prop.cd-point",
    "hinge-prop.pivot.eta",
    "hinge-prop.fiber.from-section.yes",
    "hinge-prop.fiber-frame.no-section",
    "hinge-prop.fiber-frame.no-curve",
    "hinge-prop.fiber-frame.no-length",
    "hinge-assign.unknown-prop",
    "gauge-prop.acceptance",
    "hinge-assign.no-distance",
    "material.nonlinear",
    "material.nonlinear.curve.unsupported",
    "material.nonlinear.pivot.eta",
    "link-prop.law.direction",
    "link-prop.multilinear.direction",
    "link-prop.multilinear.curve",
    "link-prop.plastic.curve",
    "link-prop.pivot.eta",
    "link-prop.type.hook",
    "link-prop.type.gap",
    "link-prop.type.other",
    "case.history.rayleigh.period-ratio",
    "case.history.damping.maxfreq",
    "case.history.damping",
    "case.geometry.large-displacement",
    "function.history.file",
];

/// Whether `rule_id` is promoted to `report.warnings` on nonlinear models.
pub fn warns(rule_id: &str) -> bool {
    if WARN_EXTRA_RULES.contains(&rule_id) {
        return true;
    }
    for kw in KEYWORDS {
        for key in kw.keys {
            if key.warn && key.id == rule_id {
                return true;
            }
            for v in key.values {
                let id = if v.id.is_empty() { key.id } else { v.id };
                if v.warn && id == rule_id {
                    return true;
                }
            }
        }
    }
    false
}
