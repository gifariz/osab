//! The SAFE text rules: tables and fields with their status (docs/phases/CONVERTER_PLAN.md, section 7).
//! Add a rule here, its handler in `import.rs` (or the module it names) and `export.rs`, and its fixture
//! folder `tests/fixtures/rules/<id>/`.
//!
//! [`TABLES`] is in the order the importer reads the tables (definitions, then objects, then what is
//! assigned to them, then loads and cases), whatever the file's order: the program writes its tables in
//! alphabetical order. Field and value spellings are those of the program's own text files (version 23.3.2);
//! a value the rules do not list is reported as unknown.

use crate::rules::{FieldRule as F, Status, TableRule, ValueRule as V};
use crate::units::Dim as D;

const DESIGN_ONLY: &str = "design settings: no effect on analysis results";
const DISPLAY_ONLY: &str = "display and program settings only";
const SUMMARY: &str = "a summary the program that wrote the file works out from other tables";
const NONLINEAR_MATERIAL: &str = "nonlinear material curve: OSAB analyses linear materials";
const CREEP: &str = "creep and shrinkage only (time-dependent analysis)";
const SELF_CHECK: &str = "worked out from the objects (a self-check value)";
const CRACKING: &str = "used only by cracked floors (task S3)";

/// Fields every table may have.
/// Section moduli and radii of gyration: OSAB works them out from the properties when it needs them.
const DERIVED: &str = "worked out from the other properties";

/// A spring's nonlinear option: linear is read; the others are reported and the spring kept linear.
const SPRING_NONLINEAR: &[V] = &[
    V::map("None (Linear)"),
    V::drop(
        "Tension Only",
        "safe.spring.nonlinear",
        "nonlinear springs are not analysed: the spring acts both ways",
    ),
    V::drop(
        "Compression Only",
        "safe.spring.nonlinear",
        "nonlinear springs are not analysed: the spring acts both ways",
    ),
    V::drop(
        "Elasto-Plastic",
        "safe.spring.nonlinear",
        "nonlinear springs are not analysed: the spring acts both ways",
    ),
];

/// Where a line or area spring's stiffness comes from: the user's numbers, or a link property (not read).
const SPRING_SOURCE: &[V] = &[
    V::map("User"),
    V::drop(
        "Link",
        "safe.spring.links",
        "a spring given by link properties is not read: its numbers are used, both ways",
    ),
];

const NONLINEAR_DATA: &str = "nonlinear or link data: no effect on a linear analysis";
const NONLINEAR_SOLUTION: &str = "nonlinear solution controls: OSAB's cases are linear or cracked";
const SLAB_PREFERENCES: &str =
    "design settings; for cracked cases the covers, bar size and inner layer of the slab design code are read";
const LONG_TERM: &str = "long-term cracking data (a long-term case is not converted)";

pub(super) const UNUSED_FLOOR_CRACKING: &str =
    "the cracked cases of the program that writes SAFE text do not use it, measured";

pub static COMMON: &[F] = &[
    F::ignore("GUID", "safe.guid", "object identifier only"),
    F::ignore("Color", "safe.color", "display only"),
    F::ignore("Notes", "safe.notes", "notes only"),
];

const fn num(field: &'static str, id: &'static str, dim: D) -> F {
    F::map(field, id, Some(dim))
}

const fn txt(field: &'static str, id: &'static str) -> F {
    F::map(field, id, None)
}

const YES_NO: &[V] = &[V::map("Yes"), V::map("No")];

const fn yes_no(field: &'static str, id: &'static str) -> F {
    F::map(field, id, None).with(YES_NO)
}

const fn whole(table: &'static str, id: &'static str, status: Status) -> TableRule {
    TableRule {
        table,
        id,
        status,
        fields: &[],
    }
}

const fn tab(table: &'static str, id: &'static str, fields: &'static [F]) -> TableRule {
    TableRule {
        table,
        id,
        status: Status::Map,
        fields,
    }
}

/// Shell modifier fields, in OSAB's order (f11 f22 f12 m11 m22 m12 v13 v23 mass weight).
pub const SHELL_MODIFIERS: [&str; 10] = [
    "f11 Modifier",
    "f22 Modifier",
    "f12 Modifier",
    "m11 Modifier",
    "m22 Modifier",
    "m12 Modifier",
    "v13 Modifier",
    "v23 Modifier",
    "Mass Modifier",
    "Weight Modifier",
];

/// Frame section modifier fields, in OSAB's order (A As2 As3 J I22 I33 mass weight).
pub const FRAME_MODIFIERS: [&str; 8] = [
    "Area Modifier",
    "As2 Modifier",
    "As3 Modifier",
    "J Modifier",
    "I22 Modifier",
    "I33 Modifier",
    "Mass Modifier",
    "Weight Modifier",
];

macro_rules! shell_modifier_rules {
    ($id:literal) => {
        [
            num("f11 Modifier", $id, D::None),
            num("f22 Modifier", $id, D::None),
            num("f12 Modifier", $id, D::None),
            num("m11 Modifier", $id, D::None),
            num("m22 Modifier", $id, D::None),
            num("m12 Modifier", $id, D::None),
            num("v13 Modifier", $id, D::None),
            num("v23 Modifier", $id, D::None),
            num("Mass Modifier", $id, D::None),
            num("Weight Modifier", $id, D::None),
        ]
    };
}

const SLAB_MODIFIERS: [F; 10] = shell_modifier_rules!("safe.slab.modifiers");
const WALL_MODIFIERS: [F; 10] = shell_modifier_rules!("safe.wall.modifiers");
const AREA_MODIFIERS: [F; 10] = shell_modifier_rules!("safe.area.modifiers");

const fn cat<const A: usize, const B: usize, const N: usize>(a: [F; A], b: [F; B]) -> [F; N] {
    let mut out = [F::ignore("", "", ""); N];
    let mut i = 0;
    while i < A {
        out[i] = a[i];
        i += 1;
    }
    while i < N {
        out[i] = b[i - A];
        i += 1;
    }
    out
}

static SLAB_FIELDS: [F; 20] = cat(
    [
        txt("Name", "safe.slab"),
        txt("Material", "safe.slab"),
        txt("Modeling Type", "safe.slab.modeling-type").with(&[
            V::map("Shell-Thin"),
            V::map("Shell-Thick"),
            V::map("Membrane"),
            V::drop(
                "Layered",
                "safe.slab.layered",
                "a layered shell: the objects using it are left out",
            ),
        ]),
        txt("Property Type", "safe.slab.type").with(&[
            V::map("Slab"),
            V::map("Drop"),
            V::map("Stiff"),
            V::map("Mat"),
            V::map("Footing"),
            V::drop(
                "Ribbed",
                "safe.slab.ribbed",
                "a ribbed or waffle slab: the objects using it are left out",
            ),
            V::drop(
                "Waffle",
                "safe.slab.ribbed",
                "a ribbed or waffle slab: the objects using it are left out",
            ),
        ]),
        num("Slab Thickness", "safe.slab", D::Length),
        txt("Orthotropic?", "safe.slab.orthotropic").with(&[
            V::map("No"),
            V::drop(
                "Yes",
                "safe.slab.orthotropic",
                "an orthotropic slab: the objects using it are left out",
            ),
        ]),
        F::ignore("Notional Size Type", "safe.notional", CREEP),
        F::ignore("Notional Auto Factor", "safe.notional", CREEP),
        F::ignore("Notional User Size", "safe.notional", CREEP),
        // Written by SAFE 23.3.2 on every slab (measured 2026-11-20); one-way for membranes.
        yes_no("One Way Load Distribution?", "safe.slab.one-way"),
    ],
    SLAB_MODIFIERS,
);

const DECK_MODIFIERS: [F; 10] = shell_modifier_rules!("safe.deck.modifiers");

/// Deck properties as the program writes them (measured 2026-11-22, `checks/safe_title_deck.cs`): a row holds
/// only its type's fields (no slab for an unfilled deck, no steel or ribs for a solid slab).
static DECK_FIELDS: [F; 24] = cat(
    [
        txt("Name", "safe.deck"),
        txt("Deck Type", "safe.deck.type").with(&[
            V::map("Filled"),
            V::map("Unfilled"),
            V::map("Solid Slab"),
        ]),
        txt("Slab Material", "safe.deck"),
        txt("Deck Material", "safe.deck"),
        num("Slab Depth", "safe.deck", D::Length),
        num("Rib Depth", "safe.deck", D::Length),
        num("Rib Width Top", "safe.deck", D::Length),
        num("Rib Width Bottom", "safe.deck", D::Length),
        num("Rib Spacing", "safe.deck", D::Length),
        num("Deck Shear Thickness", "safe.deck", D::Length),
        num("Deck Unit Weight", "safe.deck", D::Pressure),
        F::ignore("Shear Stud Diameter", "safe.deck.studs", DESIGN_ONLY),
        F::ignore("Shear Stud Height", "safe.deck.studs", DESIGN_ONLY),
        F::ignore(
            "Shear Stud Tensile Strength",
            "safe.deck.studs",
            DESIGN_ONLY,
        ),
    ],
    DECK_MODIFIERS,
);

/// Project information: the project name is the model's title (OSAB's choice); the other items are text only.
const PROJECT_TEXT: &str = "project information only";

static WALL_FIELDS: [F; 18] = cat(
    [
        txt("Name", "safe.wall"),
        txt("Material", "safe.wall"),
        txt("Modeling Type", "safe.wall.modeling-type").with(&[
            V::map("Shell-Thin"),
            V::map("Shell-Thick"),
            V::map("Membrane"),
            V::drop(
                "Layered",
                "safe.wall.layered",
                "a layered shell: the objects using it are left out",
            ),
        ]),
        num("Wall Thickness", "safe.wall", D::Length),
        yes_no("Include Auto Rigid Zone?", "safe.wall.stiff-zone"),
        F::ignore("Notional Size Type", "safe.notional", CREEP),
        F::ignore("Notional Auto Factor", "safe.notional", CREEP),
        F::ignore("Notional User Size", "safe.notional", CREEP),
    ],
    WALL_MODIFIERS,
);

/// Every table the converter knows, in the order the importer reads them.
pub static TABLES: &[TableRule] = &[
    tab(
        "PROGRAM CONTROL",
        "safe.program-control",
        &[
            F::map("ProgramName", "safe.program-control.program", None),
            F::map("Version", "safe.program-control.version", None),
            F::map("CurrUnits", "safe.program-control.units", None),
            F::ignore(
                "ProgLevel",
                "safe.program-control.level",
                "program level only",
            ),
            F::ignore("CompBmCode", "safe.program-control.codes", DESIGN_ONLY),
            F::ignore("ConcFrmCode", "safe.program-control.codes", DESIGN_ONLY),
            F::ignore("ConcSlbCode", "safe.program-control.codes", DESIGN_ONLY),
        ],
    ),
    tab(
        "PREFERENCES - TOLERANCE",
        "safe.tolerance",
        &[
            num("MaxInclVertCol", "safe.tolerance.angles", D::Angle),
            num("MaxInclHorzBmFlr", "safe.tolerance.angles", D::Angle),
            F::ignore("MergeTol", "safe.tolerance.merge", "a drawing tolerance"),
        ],
    ),
    tab(
        "ANALYSIS MODELING OPTIONS",
        "safe.modeling-options",
        &[
            txt("Two Dimensional Only", "safe.modeling-options.plate").with(YES_NO),
            txt("Rigid Diaphragm At Top", "safe.modeling-options.diaphragm").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.modeling-options.diaphragm",
                    "a rigid diaphragm at the top of the columns is left out",
                ),
            ]),
            txt("Ignore Vertical Offsets", "safe.modeling-options.offsets").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.modeling-options.offsets",
                    "objects are analysed at their own heights (vertical offsets not ignored)",
                ),
            ]),
        ],
    ),
    tab(
        "GRID DEFINITIONS - GENERAL",
        "safe.grid",
        &[
            txt("Name", "safe.grid"),
            txt("Type", "safe.grid").with(&[V::map("Cartesian")]),
            num("Ux", "safe.grid.origin", D::Length),
            num("Uy", "safe.grid.origin", D::Length),
            num("Rz", "safe.grid.origin", D::Angle),
            num("Bubble Size", "safe.grid", D::Length),
            txt("Datum Name", "safe.grid.stories"),
            num("Model Datum", "safe.grid.stories", D::Length),
            txt("Story Name Below", "safe.grid.stories"),
            num("Story Height Below", "safe.grid.stories", D::Length),
            txt("Story Name Above", "safe.grid.stories"),
            num("Story Height Above", "safe.grid.stories", D::Length),
        ],
    ),
    tab(
        "GRID DEFINITIONS - GRID LINES",
        "safe.grid-line",
        &[
            txt("Name", "safe.grid-line"),
            txt("Grid Line Type", "safe.grid-line")
                .with(&[V::map("X (Cartesian)"), V::map("Y (Cartesian)")]),
            txt("ID", "safe.grid-line"),
            num("Ordinate", "safe.grid-line", D::Length),
            yes_no("Visible", "safe.grid-line"),
            txt("Bubble Location", "safe.grid-line").with(&[V::map("End"), V::map("Start")]),
        ],
    ),
    tab(
        "MATERIAL PROPERTIES - GENERAL",
        "safe.material",
        &[
            txt("Material", "safe.material"),
            txt("Type", "safe.material.type").with(&[
                V::map("Concrete"),
                V::map("Steel"),
                V::map("Rebar"),
                V::map("Tendon"),
                V::map("ColdFormed"),
                V::map("Aluminum"),
                V::map("Masonry"),
                V::map("Other"),
                V::map("NoDesign"),
            ]),
            txt("SymType", "safe.material.sym-type").with(&[
                V::map("Isotropic"),
                V::map("Uniaxial"),
                V::map("Orthotropic"),
                V::drop(
                    "Anisotropic",
                    "safe.material.anisotropic",
                    "an anisotropic material: the objects using it are left out",
                ),
            ]),
            F::ignore("Grade", "safe.material.grade", "a label for design"),
        ],
    ),
    tab(
        "MATERIAL PROPERTIES - BASIC MECHANICAL PROPERTIES",
        "safe.material.mechanical",
        &[
            txt("Material", "safe.material.mechanical"),
            num("E1", "safe.material.mechanical", D::Pressure),
            num("U12", "safe.material.mechanical", D::None),
            num("G12", "safe.material.shear-modulus", D::Pressure),
            // An orthotropic material's other moduli (measured 2026-11-22, `checks/safe_orthotropic_text.cs`).
            num("E2", "safe.material.orthotropic", D::Pressure),
            num("E3", "safe.material.orthotropic", D::Pressure),
            num("U13", "safe.material.orthotropic", D::None),
            num("U23", "safe.material.orthotropic", D::None),
            num("G13", "safe.material.orthotropic", D::Pressure),
            num("G23", "safe.material.orthotropic", D::Pressure),
            num("UnitWeight", "safe.material.mechanical", D::WeightDensity),
            num("UnitMass", "safe.material.unit-mass", D::MassDensity),
            txt("DensityType", "safe.material.mechanical")
                .with(&[V::map("Weight"), V::map("Mass")]),
            F::ignore(
                "A1",
                "safe.material.thermal",
                "thermal expansion: OSAB has no temperature loads",
            ),
            F::ignore(
                "A2",
                "safe.material.thermal",
                "thermal expansion: OSAB has no temperature loads",
            ),
            F::ignore(
                "A3",
                "safe.material.thermal",
                "thermal expansion: OSAB has no temperature loads",
            ),
        ],
    ),
    tab(
        "MATERIAL PROPERTIES - CONCRETE DATA",
        "safe.material.concrete",
        &[
            txt("Material", "safe.material.concrete"),
            num("Fc", "safe.material.concrete", D::Pressure),
            yes_no("IsUserFr", "safe.material.concrete.fr"),
            num("UserFr", "safe.material.concrete.fr", D::Pressure),
            txt("LtWtConc", "safe.material.lightweight").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.material.lightweight",
                    "lightweight concrete: its factor on the modulus of rupture is not used",
                ),
            ]),
            // The lightweight factor (1 for normal weight; SAFE 23.3.2 writes it): design only.
            F::ignore("LtWtFact", "safe.material.lightweight-factor", DESIGN_ONLY),
            F::ignore("SSCurveOpt", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SSHysType", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SFc", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SCap", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("FinalSlope", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("FAngle", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("DAngle", "safe.material.curve", NONLINEAR_MATERIAL),
        ],
    ),
    tab(
        "MATERIAL PROPERTIES - STEEL DATA",
        "safe.material.steel",
        &[
            txt("Material", "safe.material.steel"),
            num("Fy", "safe.material.steel", D::Pressure),
            num("Fu", "safe.material.steel", D::Pressure),
            F::ignore("Fye", "safe.material.expected", DESIGN_ONLY),
            F::ignore("Fue", "safe.material.expected", DESIGN_ONLY),
            F::ignore("SSCurveOpt", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SSHysType", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SHard", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SMax", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SRup", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("FinalSlope", "safe.material.curve", NONLINEAR_MATERIAL),
        ],
    ),
    tab(
        "MATERIAL PROPERTIES - REBAR DATA",
        "safe.material.steel",
        &[
            txt("Material", "safe.material.steel"),
            num("Fy", "safe.material.steel", D::Pressure),
            num("Fu", "safe.material.steel", D::Pressure),
            F::ignore("Fye", "safe.material.expected", DESIGN_ONLY),
            F::ignore("Fue", "safe.material.expected", DESIGN_ONLY),
            F::ignore("SSCurveOpt", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SSHysType", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SHard", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SCap", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("FinalSlope", "safe.material.curve", NONLINEAR_MATERIAL),
        ],
    ),
    tab(
        "MATERIAL PROPERTIES - TENDON DATA",
        "safe.material.steel",
        &[
            txt("Material", "safe.material.steel"),
            num("Fy", "safe.material.steel", D::Pressure),
            num("Fu", "safe.material.steel", D::Pressure),
            F::ignore("SSCurveOpt", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("SSHysType", "safe.material.curve", NONLINEAR_MATERIAL),
            F::ignore("FinalSlope", "safe.material.curve", NONLINEAR_MATERIAL),
        ],
    ),
    // Hysteresis data of a material of type Other (SAFE 23.3.2, 2026-11-20): nonlinear analysis only.
    whole(
        "MATERIAL PROPERTIES - OTHER DATA",
        "safe.material.curve",
        Status::Ignore(NONLINEAR_MATERIAL),
    ),
    // Rib positions of ribbed slabs (SAFE 23.3.2): ribbed slabs are left out with their objects.
    whole(
        "AREA ASSIGNMENTS - SLAB RIB LOCATIONS",
        "safe.slab.rib-locations",
        Status::Ignore("rib positions of ribbed slabs, which are left out with the objects using them"),
    ),
    // Bar sizes: the cracked floors' bars by name (the cracking options' Quick bars, the design preferences'
    // bar size).
    tab(
        "REINFORCING BAR SIZES",
        "safe.bar-sizes",
        &[
            txt("Name", "safe.bar-sizes"),
            num("Diameter", "safe.bar-sizes", D::Length),
            num("Area", "safe.bar-sizes", D::Area),
        ],
    ),
    tab(
        "FRAME SECTION PROPERTY DEFINITIONS - CONCRETE RECTANGULAR",
        "safe.frame-section",
        &[
            txt("Name", "safe.frame-section"),
            txt("Material", "safe.frame-section"),
            num("Depth", "safe.frame-section", D::Length),
            num("Width", "safe.frame-section", D::Length),
            num("Area Modifier", "safe.frame-section.modifiers", D::None),
            num("As2 Modifier", "safe.frame-section.modifiers", D::None),
            num("As3 Modifier", "safe.frame-section.modifiers", D::None),
            num("J Modifier", "safe.frame-section.modifiers", D::None),
            num("I22 Modifier", "safe.frame-section.modifiers", D::None),
            num("I33 Modifier", "safe.frame-section.modifiers", D::None),
            num("Mass Modifier", "safe.frame-section.modifiers", D::None),
            num("Weight Modifier", "safe.frame-section.modifiers", D::None),
            yes_no("Rigid Zone?", "safe.frame-section.stiff-zone"),
            txt("Column Drop Panel?", "safe.frame-section.capital").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.frame-section.capital",
                    "a column drop panel or capital: the frames using the section are left out",
                ),
            ]),
            txt("Include Column Capital?", "safe.frame-section.capital").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.frame-section.capital",
                    "a column drop panel or capital: the frames using the section are left out",
                ),
            ]),
            F::ignore(
                "Section Type",
                "safe.frame-section.kind",
                "OSAB works out beams and columns from the angle limits",
            ),
            F::ignore("Cover Top", "safe.frame-section.covers", CRACKING),
            F::ignore("Cover Bottom", "safe.frame-section.covers", CRACKING),
            F::ignore(
                "From File?",
                "safe.frame-section.design",
                "where the section came from: no effect",
            ),
            F::ignore(
                "Flange Dimension Option",
                "safe.frame-section.design",
                DESIGN_ONLY,
            ),
            F::ignore(
                "Longitudinal Rebar Material",
                "safe.frame-section.design",
                DESIGN_ONLY,
            ),
            F::ignore(
                "Shear Rebar Material",
                "safe.frame-section.design",
                DESIGN_ONLY,
            ),
            F::ignore("Notional Size Type", "safe.notional", CREEP),
            F::ignore("Notional Auto Factor", "safe.notional", CREEP),
            F::ignore("Notional User Size", "safe.notional", CREEP),
        ],
    ),
    // Measured 2026-11-21 (SAFE 23.3.2, checks/safe_spellings.cs): the program's tables of the other shapes.
    tab(
        "FRAME SECTION PROPERTY DEFINITIONS - GENERAL",
        "safe.frame-section.general",
        &[
            txt("Name", "safe.frame-section.general"),
            txt("Material", "safe.frame-section.general"),
            num("Depth", "safe.frame-section.general", D::Length),
            num("Width", "safe.frame-section.general", D::Length),
            num("Area", "safe.frame-section.general", D::Area),
            num("As2", "safe.frame-section.general", D::Area),
            num("As3", "safe.frame-section.general", D::Area),
            num("I33", "safe.frame-section.general", D::Inertia),
            num("I22", "safe.frame-section.general", D::Inertia),
            num("I23", "safe.frame-section.general", D::Inertia),
            num("J", "safe.frame-section.general", D::Inertia),
            num("CG Offset3", "safe.frame-section.offsets", D::Length),
            num("CG Offset2", "safe.frame-section.offsets", D::Length),
            num("SC Offset3", "safe.frame-section.offsets", D::Length),
            num("SC Offset2", "safe.frame-section.offsets", D::Length),
            F::ignore("S33Pos", "safe.frame-section.derived", DERIVED),
            F::ignore("S33Neg", "safe.frame-section.derived", DERIVED),
            F::ignore("S22Pos", "safe.frame-section.derived", DERIVED),
            F::ignore("S22Neg", "safe.frame-section.derived", DERIVED),
            F::ignore("R33", "safe.frame-section.derived", DERIVED),
            F::ignore("R22", "safe.frame-section.derived", DERIVED),
            F::ignore("Z33", "safe.frame-section.derived", DERIVED),
            F::ignore("Z22", "safe.frame-section.derived", DERIVED),
            F::ignore("PNA Offset3", "safe.frame-section.design", DESIGN_ONLY),
            F::ignore("PNA Offset2", "safe.frame-section.design", DESIGN_ONLY),
            F::ignore(
                "Section Type",
                "safe.frame-section.kind",
                "OSAB works out beams and columns from the angle limits",
            ),
            num("Area Modifier", "safe.frame-section.modifiers", D::None),
            num("As2 Modifier", "safe.frame-section.modifiers", D::None),
            num("As3 Modifier", "safe.frame-section.modifiers", D::None),
            num("J Modifier", "safe.frame-section.modifiers", D::None),
            num("I22 Modifier", "safe.frame-section.modifiers", D::None),
            num("I33 Modifier", "safe.frame-section.modifiers", D::None),
            num("Mass Modifier", "safe.frame-section.modifiers", D::None),
            num("Weight Modifier", "safe.frame-section.modifiers", D::None),
            F::ignore(
                "From File?",
                "safe.frame-section.design",
                "where the section came from: no effect",
            ),
            F::ignore("Notional Size Type", "safe.notional", CREEP),
            F::ignore("Notional Auto Factor", "safe.notional", CREEP),
            F::ignore("Notional User Size", "safe.notional", CREEP),
        ],
    ),
    tab(
        "FRAME SECTION PROPERTY DEFINITIONS - CONCRETE CIRCLE",
        "safe.frame-section.circle",
        &[
            txt("Name", "safe.frame-section.circle"),
            txt("Material", "safe.frame-section.circle"),
            num("Diameter", "safe.frame-section.circle", D::Length),
            yes_no("Rigid Zone?", "safe.frame-section.stiff-zone"),
            txt("Column Drop Panel?", "safe.frame-section.capital").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.frame-section.capital",
                    "a column drop panel or capital: the frames using the section are left out",
                ),
            ]),
            txt("Include Column Capital?", "safe.frame-section.capital").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.frame-section.capital",
                    "a column drop panel or capital: the frames using the section are left out",
                ),
            ]),
            num("Area Modifier", "safe.frame-section.modifiers", D::None),
            num("As2 Modifier", "safe.frame-section.modifiers", D::None),
            num("As3 Modifier", "safe.frame-section.modifiers", D::None),
            num("J Modifier", "safe.frame-section.modifiers", D::None),
            num("I22 Modifier", "safe.frame-section.modifiers", D::None),
            num("I33 Modifier", "safe.frame-section.modifiers", D::None),
            num("Mass Modifier", "safe.frame-section.modifiers", D::None),
            num("Weight Modifier", "safe.frame-section.modifiers", D::None),
            F::ignore(
                "From File?",
                "safe.frame-section.design",
                "where the section came from: no effect",
            ),
            F::ignore("Notional Size Type", "safe.notional", CREEP),
            F::ignore("Notional Auto Factor", "safe.notional", CREEP),
            F::ignore("Notional User Size", "safe.notional", CREEP),
        ],
    ),
    tab(
        "FRAME SECTION PROPERTY DEFINITIONS - STEEL I/WIDE FLANGE",
        "safe.frame-section.i",
        &[
            txt("Name", "safe.frame-section.i"),
            txt("Material", "safe.frame-section.i"),
            num("Total Depth", "safe.frame-section.i", D::Length),
            num("Top Flange Width", "safe.frame-section.i", D::Length),
            num("Top Flange Thickness", "safe.frame-section.i", D::Length),
            num("Web Thickness", "safe.frame-section.i", D::Length),
            num("Bottom Flange Width", "safe.frame-section.i", D::Length),
            num("Bottom Flange Thickness", "safe.frame-section.i", D::Length),
            num("Fillet Radius", "safe.frame-section.fillet", D::Length),
            F::ignore(
                "File Name",
                "safe.frame-section.design",
                "where the section came from: its dimensions are in the row",
            ),
            F::ignore(
                "Section in File",
                "safe.frame-section.design",
                "where the section came from: its dimensions are in the row",
            ),
            num("Area Modifier", "safe.frame-section.modifiers", D::None),
            num("As2 Modifier", "safe.frame-section.modifiers", D::None),
            num("As3 Modifier", "safe.frame-section.modifiers", D::None),
            num("J Modifier", "safe.frame-section.modifiers", D::None),
            num("I22 Modifier", "safe.frame-section.modifiers", D::None),
            num("I33 Modifier", "safe.frame-section.modifiers", D::None),
            num("Mass Modifier", "safe.frame-section.modifiers", D::None),
            num("Weight Modifier", "safe.frame-section.modifiers", D::None),
            F::ignore(
                "From File?",
                "safe.frame-section.design",
                "where the section came from: no effect",
            ),
            F::ignore("Notional Size Type", "safe.notional", CREEP),
            F::ignore("Notional Auto Factor", "safe.notional", CREEP),
            F::ignore("Notional User Size", "safe.notional", CREEP),
        ],
    ),
    whole(
        "FRAME SECTION PROPERTY DEFINITIONS - AUTO SELECT LIST",
        "safe.auto-select",
        Status::Ignore("lists of sections for design: a frame on a list is reported"),
    ),
    tab("SLAB PROPERTY DEFINITIONS", "safe.slab", &SLAB_FIELDS),
    tab("DECK PROPERTY DEFINITIONS", "safe.deck", &DECK_FIELDS),
    tab(
        "WALL PROPERTY DEFINITIONS - SPECIFIED",
        "safe.wall",
        &WALL_FIELDS,
    ),
    // Spring properties, as the program writes them (measured 2026-11-22 in its texts, its spellings kept:
    // "Stiffnes U1", "Vertical Stffness"); every field is written, nothing left to a default.
    tab(
        "SPRING PROPERTY DEFINITIONS - POINT SPRINGS",
        "safe.spring.point",
        &[
            txt("Name", "safe.spring.point"),
            num("Stiffness UX", "safe.spring.point", D::Spring),
            num("Stiffness UY", "safe.spring.point", D::Spring),
            num("Stiffness UZ", "safe.spring.point", D::Spring),
            num("Stiffness RX", "safe.spring.point", D::RotSpring),
            num("Stiffness RY", "safe.spring.point", D::RotSpring),
            num("Stiffness RZ", "safe.spring.point", D::RotSpring),
            txt("Nonlinearity Specification", "safe.spring.point").with(&[
                V::map("Quick"),
                V::drop(
                    "From Links",
                    "safe.spring.links",
                    "a spring given by link properties is not read: the spring acts both ways with its stiffness",
                ),
            ]),
            txt("Nonlinear Option", "safe.spring.point").with(SPRING_NONLINEAR),
            F::ignore("Compression Stiffness", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Compression Strength", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Tension Stiffness", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Tension Strength", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Link Property", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Link Axial Direction", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Link Axis 2 Angle", "safe.spring.nonlinear-data", NONLINEAR_DATA),
        ],
    ),
    // A line spring: vertical and rotational stiffness per length, the frame's U2 and R1 (measured 2026-11-22: a
    // beam on line springs analysed by the program gave OSAB's results to 7e-8).
    tab(
        "SPRING PROPERTY DEFINITIONS - LINE SPRINGS",
        "safe.spring.line",
        &[
            txt("Name", "safe.spring.line"),
            txt("Stiffness Option", "safe.spring.line").with(SPRING_SOURCE),
            num("Vertical Stffness", "safe.spring.line", D::LineSpring),
            num("Rotational Stffness", "safe.spring.line", D::Force),
            txt("Nonlinear Option", "safe.spring.line").with(SPRING_NONLINEAR),
            F::ignore("Compression Stiffness", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Compression Strength", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Tension Stiffness", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Tension Strength", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Link Property", "safe.spring.nonlinear-data", NONLINEAR_DATA),
        ],
    ),
    tab(
        "SPRING PROPERTY DEFINITIONS - AREA SPRINGS",
        "safe.spring.area",
        &[
            txt("Name", "safe.spring.area"),
            txt("Stiffness Option", "safe.spring.area").with(SPRING_SOURCE),
            num("Stiffnes U1", "safe.spring.area", D::AreaSpring),
            num("Stiffnes U2", "safe.spring.area", D::AreaSpring),
            num("Stiffnes U3", "safe.spring.area", D::AreaSpring),
            txt("Nonlinear Option for U3", "safe.spring.area").with(&[
                V::map("None"),
                V::drop(
                    "Compression Only",
                    "safe.spring.nonlinear",
                    "nonlinear springs are not analysed: the spring acts both ways",
                ),
                V::drop(
                    "Tension Only",
                    "safe.spring.nonlinear",
                    "nonlinear springs are not analysed: the spring acts both ways",
                ),
                V::drop(
                    "Elasto-Plastic",
                    "safe.spring.nonlinear",
                    "nonlinear springs are not analysed: the spring acts both ways",
                ),
            ]),
            F::ignore("Compression Stiffness", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Compression Strength", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Tension Stiffness", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Tension Strength", "safe.spring.nonlinear-data", NONLINEAR_DATA),
            F::ignore("Link Property", "safe.spring.nonlinear-data", NONLINEAR_DATA),
        ],
    ),
    whole(
        "TENDON SECTION PROPERTIES",
        "safe.tendon-sections",
        Status::Ignore("tendon definitions: no effect while no tendon uses them"),
    ),
    tab(
        "POINT OBJECT CONNECTIVITY",
        "safe.point",
        &[
            txt("UniqueName", "safe.point"),
            num("X", "safe.point", D::Length),
            num("Y", "safe.point", D::Length),
            num("Z", "safe.point", D::Length),
            F::ignore(
                "IsSpecial",
                "safe.point.special",
                "a point kept as a joint: OSAB keeps every point",
            ),
            txt("Is Auto Point", "safe.point.auto").with(&[
                V::map("No"),
                V::ignore(
                    "Yes",
                    "safe.point.auto",
                    "a point the program that wrote the file made itself: kept as a joint",
                ),
            ]),
        ],
    ),
    tab(
        "BEAM OBJECT CONNECTIVITY",
        "safe.frame",
        &[
            txt("Unique Name", "safe.frame"),
            txt("UniquePtI", "safe.frame"),
            txt("UniquePtJ", "safe.frame"),
            F::ignore("Length", "safe.frame.length", SELF_CHECK),
        ],
    ),
    tab(
        "BRACE OBJECT CONNECTIVITY",
        "safe.frame",
        &[
            txt("Unique Name", "safe.frame"),
            txt("UniquePtI", "safe.frame"),
            txt("UniquePtJ", "safe.frame"),
            F::ignore("Length", "safe.frame.length", SELF_CHECK),
        ],
    ),
    tab(
        "COLUMN OBJECT CONNECTIVITY",
        "safe.frame",
        &[
            txt("Unique Name", "safe.frame"),
            txt("UniquePtI", "safe.frame"),
            txt("UniquePtJ", "safe.frame"),
            F::ignore("Length", "safe.frame.length", SELF_CHECK),
        ],
    ),
    // Null lines and areas (no section): SAFE 23.3.2 writes them in tables of their own (measured 2026-11-20).
    tab(
        "NULL LINE OBJECT CONNECTIVITY",
        "safe.frame",
        &[
            txt("Unique Name", "safe.frame"),
            txt("UniquePtI", "safe.frame"),
            txt("UniquePtJ", "safe.frame"),
            F::ignore("Length", "safe.frame.length", SELF_CHECK),
        ],
    ),
    tab(
        "FLOOR OBJECT CONNECTIVITY",
        "safe.area",
        &[
            txt("Unique Name", "safe.area"),
            txt("UniqueName", "safe.area"),
            txt("UniquePt1", "safe.area"),
            txt("UniquePt2", "safe.area"),
            txt("UniquePt3", "safe.area"),
            txt("UniquePt4", "safe.area"),
            num("Order", "safe.area.order", D::None),
            F::ignore("Area", "safe.area.size", SELF_CHECK),
            F::ignore("Perimeter", "safe.area.size", SELF_CHECK),
        ],
    ),
    tab(
        "NULL AREA OBJECT CONNECTIVITY",
        "safe.area",
        &[
            txt("Unique Name", "safe.area"),
            txt("UniqueName", "safe.area"),
            txt("UniquePt1", "safe.area"),
            txt("UniquePt2", "safe.area"),
            txt("UniquePt3", "safe.area"),
            txt("UniquePt4", "safe.area"),
            num("Order", "safe.area.order", D::None),
            F::ignore("Area", "safe.area.size", SELF_CHECK),
            F::ignore("Perimeter", "safe.area.size", SELF_CHECK),
        ],
    ),
    tab(
        "WALL OBJECT CONNECTIVITY",
        "safe.area",
        &[
            txt("Unique Name", "safe.area"),
            txt("UniqueName", "safe.area"),
            txt("UniquePt1", "safe.area"),
            txt("UniquePt2", "safe.area"),
            txt("UniquePt3", "safe.area"),
            txt("UniquePt4", "safe.area"),
            num("Order", "safe.area.order", D::None),
            F::ignore("Area", "safe.area.size", SELF_CHECK),
            F::ignore("Perimeter", "safe.area.size", SELF_CHECK),
        ],
    ),
    tab(
        "GROUP DEFINITIONS",
        "safe.group",
        &[
            txt("Name", "safe.group"),
            F::ignore("Steel Design?", "safe.group.design", DESIGN_ONLY),
            F::ignore("Concrete Design?", "safe.group.design", DESIGN_ONLY),
            F::ignore("Composite Design?", "safe.group.design", DESIGN_ONLY),
        ],
    ),
    tab(
        "JOINT ASSIGNMENTS - SPRINGS",
        "safe.spring.assign",
        &[
            txt("UniqueName", "safe.spring.assign"),
            txt("SpringProp", "safe.spring.assign"),
        ],
    ),
    tab(
        "FRAME ASSIGNMENTS - LINE SPRINGS",
        "safe.spring.assign",
        &[
            txt("UniqueName", "safe.spring.assign"),
            txt("Spring Property", "safe.spring.assign"),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - AREA SPRINGS",
        "safe.spring.assign",
        &[
            txt("UniqueName", "safe.spring.assign"),
            txt("Spring Property", "safe.spring.assign"),
        ],
    ),
    tab(
        "JOINT ASSIGNMENTS - RESTRAINTS",
        "safe.restraint",
        &[
            txt("UniqueName", "safe.restraint"),
            yes_no("UX", "safe.restraint"),
            yes_no("UY", "safe.restraint"),
            yes_no("UZ", "safe.restraint"),
            yes_no("RX", "safe.restraint"),
            yes_no("RY", "safe.restraint"),
            yes_no("RZ", "safe.restraint"),
        ],
    ),
    tab(
        "FRAME ASSIGNMENTS - SECTION PROPERTIES",
        "safe.frame.section",
        &[
            txt("UniqueName", "safe.frame.section"),
            txt("Section Property", "safe.frame.section"),
            F::ignore(
                "Shape",
                "safe.frame.section.shape",
                "the section's shape, read from its definition",
            ),
            // N.A., else the name of a list (reported as safe.frame.section.auto-select).
            txt("Auto Select List", "safe.frame.section.auto-select"),
        ],
    ),
    tab(
        "FRAME ASSIGNMENTS - END LENGTH OFFSETS",
        "safe.frame.offsets",
        &[
            txt("UniqueName", "safe.frame.offsets"),
            txt("Offset Option", "safe.frame.offsets").with(&[V::map("Auto"), V::map("User")]),
            num("Offset I", "safe.frame.offsets", D::Length),
            num("Offset J", "safe.frame.offsets", D::Length),
            num("Rigid Factor", "safe.frame.offsets", D::None),
            txt("Self Weight Option", "safe.frame.offsets.self-weight").with(&[V::map("Auto")]),
        ],
    ),
    tab(
        "FRAME ASSIGNMENTS - INSERTION POINT",
        "safe.frame.insertion",
        &[
            txt("UniqueName", "safe.frame.insertion"),
            txt("Cardinal Point", "safe.frame.insertion"),
            yes_no("Mirror2", "safe.frame.insertion"),
            yes_no("Mirror3", "safe.frame.insertion"),
            yes_no("No Transform Stiffness", "safe.frame.insertion"),
            txt("Offset CSys", "safe.frame.insertion.offsets")
                .with(&[V::map("Local"), V::map("Global")]),
            num("XI", "safe.frame.insertion.offsets", D::Length),
            num("YI", "safe.frame.insertion.offsets", D::Length),
            num("ZI", "safe.frame.insertion.offsets", D::Length),
            num("XJ", "safe.frame.insertion.offsets", D::Length),
            num("YJ", "safe.frame.insertion.offsets", D::Length),
            num("ZJ", "safe.frame.insertion.offsets", D::Length),
        ],
    ),
    tab(
        "FRAME ASSIGNMENTS - LOCAL AXES",
        "safe.frame.angle",
        &[
            txt("UniqueName", "safe.frame.angle"),
            num("Angle", "safe.frame.angle", D::Angle),
        ],
    ),
    tab(
        "FRAME ASSIGNMENTS - FRAME AUTO MESH OPTIONS",
        "safe.frame.auto-mesh",
        &[
            txt("UniqueName", "safe.frame.auto-mesh"),
            txt("Auto Mesh", "safe.frame.auto-mesh.no").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "safe.frame.auto-mesh.no",
                    "the frame is not joined to joints along it and frames crossing it",
                ),
            ]),
            txt("At Intermediate Joints", "safe.frame.auto-mesh.no").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "safe.frame.auto-mesh.no",
                    "the frame is not joined to joints along it",
                ),
            ]),
            txt("At Intersections", "safe.frame.auto-mesh.no").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "safe.frame.auto-mesh.no",
                    "the frame is not joined to frames crossing it",
                ),
            ]),
            F::ignore(
                "Min Number?",
                "safe.frame.auto-mesh.pieces",
                "pieces between joints: no effect on a linear frame",
            ),
            F::ignore(
                "Max Length?",
                "safe.frame.auto-mesh.pieces",
                "pieces between joints: no effect on a linear frame",
            ),
            F::ignore(
                "Segment Length",
                "safe.frame.auto-mesh.pieces",
                "pieces between joints: no effect on a linear frame",
            ),
        ],
    ),
    // The program writes one of the two (measured in its own texts).
    tab(
        "FRAME ASSIGNMENTS - OUTPUT STATIONS",
        "safe.frame.stations",
        &[
            txt("UniqueName", "safe.frame.stations"),
            txt("Station Option", "safe.frame.stations")
                .with(&[V::map("Min Stations"), V::map("Max Spacing")]),
            num("Min Stations", "safe.frame.stations", D::None),
            num("Max Spacing", "safe.frame.stations", D::Length),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - SECTION PROPERTIES",
        "safe.area.section",
        &[
            txt("UniqueName", "safe.area.section"),
            txt("Section Property", "safe.area.section"),
            F::ignore(
                "Property Type",
                "safe.area.section.type",
                "the property's type, read from its definition",
            ),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - FLOOR AUTO MESH OPTIONS",
        "safe.area.floor-mesh",
        &[
            txt("UniqueName", "safe.area.floor-mesh"),
            txt("Mesh Option", "safe.area.floor-mesh")
                .with(&[V::map("Default"), V::map("No Auto Mesh")]),
            yes_no("Add Restraints", "safe.area.floor-mesh"),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - WALL AUTO MESH OPTIONS",
        "safe.area.wall-mesh",
        &[
            txt("UniqueName", "safe.area.wall-mesh"),
            txt("Mesh Option", "safe.area.wall-mesh").with(&[V::map("Auto Rectangular")]),
            yes_no("Add Restraints", "safe.area.wall-mesh"),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - AUTO EDGE CONSTRAINTS",
        "safe.area.edge-constraint",
        &[
            txt("UniqueName", "safe.area.edge-constraint"),
            txt("Constraint", "safe.area.edge-constraint.no").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "safe.area.edge-constraint.no",
                    "OSAB always ties joints on an area's edges to it",
                ),
            ]),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - INSERTION POINT",
        "safe.area.insertion",
        &[
            txt("UniqueName", "safe.area.insertion"),
            txt("Cardinal Point", "safe.area.insertion").with(&[
                V::map("Top"),
                V::map("Middle"),
                V::map("Bottom"),
            ]),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - LOCAL AXES",
        "safe.area.angle",
        &[
            txt("UniqueName", "safe.area.angle"),
            num("Angle", "safe.area.angle", D::Angle),
        ],
    ),
    tab(
        "AREA ASSIGNMENTS - STIFFNESS MODIFIERS",
        "safe.area.modifiers",
        &cat::<1, 10, 11>(
            [txt("UniqueName", "safe.area.modifiers")],
            AREA_MODIFIERS,
        ),
    ),
    whole(
        "AREA ASSIGNMENTS - FLOOR CRACKING",
        "safe.area.cracking",
        Status::Ignore(UNUSED_FLOOR_CRACKING),
    ),
    whole(
        "FRAME ASSIGNMENTS - FLOOR CRACKING",
        "safe.frame.cracking",
        Status::Ignore(UNUSED_FLOOR_CRACKING),
    ),
    tab(
        "LOAD PATTERN DEFINITIONS",
        "safe.pattern",
        &[
            txt("Name", "safe.pattern"),
            txt("Type", "safe.pattern").with(&[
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
            num("Self Weight Multiplier", "safe.pattern", D::None),
            txt("Is Auto Load", "safe.pattern.auto").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.pattern.auto",
                    "a pattern whose loads the program that wrote the file makes itself: they are left out",
                ),
            ]),
        ],
    ),
    tab(
        "SHELL UNIFORM LOAD SETS",
        "safe.load-set",
        &[
            txt("Name", "safe.load-set"),
            txt("Load Pattern", "safe.load-set"),
            num("Load Value", "safe.load-set", D::Pressure),
        ],
    ),
    tab(
        "JOINT LOADS ASSIGNMENTS - FORCE",
        "safe.joint-load",
        &[
            txt("UniqueName", "safe.joint-load"),
            txt("Load Pattern", "safe.joint-load"),
            num("FX", "safe.joint-load", D::Force),
            num("FY", "safe.joint-load", D::Force),
            num("FZ", "safe.joint-load", D::Force),
            num("MX", "safe.joint-load", D::Moment),
            num("MY", "safe.joint-load", D::Moment),
            num("MZ", "safe.joint-load", D::Moment),
            num("X Dimension", "safe.joint-load.patch", D::Length),
            num("Y Dimension", "safe.joint-load.patch", D::Length),
        ],
    ),
    tab(
        "FRAME LOADS ASSIGNMENTS - DISTRIBUTED",
        "safe.frame-load",
        &[
            txt("UniqueName", "safe.frame-load"),
            txt("Load Pattern", "safe.frame-load"),
            txt("Load Type", "safe.frame-load").with(&[
                V::map("Force"),
                V::drop(
                    "Moment",
                    "safe.frame-load.moment",
                    "a distributed moment on a frame: left out",
                ),
            ]),
            txt("Direction", "safe.frame-load").with(LOAD_DIRECTIONS),
            txt("Distance Type", "safe.frame-load")
                .with(&[V::map("Relative"), V::map("Absolute")]),
            num("Relative Distance A", "safe.frame-load", D::None),
            num("Relative Distance B", "safe.frame-load", D::None),
            num("Absolute Distance A", "safe.frame-load", D::Length),
            num("Absolute Distance B", "safe.frame-load", D::Length),
            num("Force A", "safe.frame-load", D::LineForce),
            num("Force B", "safe.frame-load", D::LineForce),
        ],
    ),
    tab(
        "AREA LOAD ASSIGNMENTS - UNIFORM",
        "safe.area-load",
        &[
            txt("UniqueName", "safe.area-load"),
            txt("Load Pattern", "safe.area-load"),
            txt("Direction", "safe.area-load").with(LOAD_DIRECTIONS),
            txt("Dir", "safe.area-load").with(LOAD_DIRECTIONS),
            num("Load", "safe.area-load", D::Pressure),
        ],
    ),
    tab(
        "AREA LOAD ASSIGNMENTS - UNIFORM LOAD SETS",
        "safe.area-load-set",
        &[
            txt("UniqueName", "safe.area-load-set"),
            txt("Load Set", "safe.area-load-set"),
        ],
    ),
    tab(
        "LOAD CASE DEFINITIONS - LINEAR STATIC",
        "safe.case",
        &[
            txt("Name", "safe.case"),
            txt("Load Type", "safe.case").with(&[
                V::map("Load"),
                V::drop(
                    "Accel",
                    "safe.case.accel",
                    "an acceleration load in a linear static case: left out",
                ),
            ]),
            txt("Load Name", "safe.case"),
            num("Load SF", "safe.case", D::None),
            txt("Initial Condition", "safe.case.initial").with(&[
                V::map("Unstressed"),
                V::drop(
                    "Nonlinear Case",
                    "safe.case.initial",
                    "a case that starts from the end of a nonlinear case: left out",
                ),
            ]),
            // None, else a group's name (the case is then left out: safe.case.exclude-group).
            txt("Exclude Group", "safe.case.exclude-group"),
            F::ignore(
                "Mass Source",
                "safe.case.mass-source",
                "a linear static case uses no mass",
            ),
            F::ignore("Design Type", "safe.case.design", DESIGN_ONLY),
            // The scale of an acceleration load (written by SAFE 23.3.2, measured 2026-11-20): the load itself
            // is left out (`safe.case.accel`).
            F::ignore(
                "Trans Accel SF",
                "safe.case.accel-scale",
                "the scale of an acceleration load, which is left out with its load",
            ),
            F::ignore(
                "Nonlinear Case",
                "safe.case.nonlinear-case",
                "the nonlinear case a case starts from (read with its initial condition)",
            ),
        ],
    ),
    // Nonlinear static cases: OSAB holds a short-term cracked case (a sequence of linear analyses) or, without
    // a cracked option, the linear sum of the loads; anything nonlinear beyond that is not converted.
    tab(
        "LOAD CASE DEFINITIONS - NONLINEAR STATIC",
        "safe.case.nonlinear",
        &[
            txt("Name", "safe.case.nonlinear"),
            F::ignore("Mass Source", "safe.case.nonlinear.mass", "the mass of a static case: no effect"),
            txt("Initial Condition", "safe.case.nonlinear").with(&[
                V::map("Unstressed"),
                V::drop(
                    "Nonlinear Case",
                    "safe.case.nonlinear.initial",
                    "a case continuing another: left out",
                ),
            ]),
            F::ignore(
                "Nonlinear Case",
                "safe.case.nonlinear-case",
                "the nonlinear case a case starts from (read with its initial condition)",
            ),
            txt("Load Type", "safe.case.nonlinear").with(&[
                V::map("Load"),
                V::drop(
                    "Accel",
                    "safe.case.nonlinear.accel",
                    "an acceleration load: left out with its case",
                ),
            ]),
            txt("Load Name", "safe.case.nonlinear"),
            num("Load SF", "safe.case.nonlinear", D::None),
            F::ignore("Trans Accel SF", "safe.case.accel-scale", "the scale of an acceleration load"),
            F::ignore("Rot Accel SF", "safe.case.accel-scale", "the scale of an acceleration load"),
            F::ignore("Modal Case", "safe.case.nonlinear.modal", "the modal case of a mode load"),
            txt("Geometric Nonlinearity", "safe.case.nonlinear").with(&[
                V::map("None"),
                V::drop(
                    "P-Delta",
                    "safe.case.nonlinear.geometry",
                    "geometric nonlinearity: left out with its case",
                ),
                V::drop(
                    "P-Delta plus Large Displacements",
                    "safe.case.nonlinear.geometry",
                    "geometric nonlinearity: left out with its case",
                ),
            ]),
            F::ignore("Results Type", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Min States", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max States", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Positive Only", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max Total Steps", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max Null Steps", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Event Tolerance", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max Events", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max CS Iterations", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max NR Iterations", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Iteration Tolerance", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Line Search?", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max Searches", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Search Tolerance", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Search Factor", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Stop Analysis?", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Min Event Step Size", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Max Null Events per Step", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            F::ignore("Use Correction Step?", "safe.case.nonlinear.solution", NONLINEAR_SOLUTION),
            txt("Cracked Option", "safe.case.cracked").with(&[
                V::map("None"),
                V::map("Short Term"),
                V::drop(
                    "Long Term",
                    "safe.case.cracked.long-term",
                    "long-term cracking (creep and shrinkage): the case is the linear sum of its loads",
                ),
            ]),
            F::ignore("Long Term Option", "safe.case.cracked.long-term-data", LONG_TERM),
            F::ignore("Age at Loading", "safe.case.cracked.long-term-data", LONG_TERM),
            F::ignore("Cracked Age", "safe.case.cracked.long-term-data", LONG_TERM),
            F::ignore("Creep Coefficient", "safe.case.cracked.long-term-data", LONG_TERM),
            F::ignore("Shrinkage Strain", "safe.case.cracked.long-term-data", LONG_TERM),
            // OSAB checks the largest vertical displacement, the one the program's log shows either way.
            txt("Convergence Check Type", "safe.case.cracked").with(&[
                V::map("SRSS of Vertical Displacements"),
                V::map("Max of Vertical Displacements"),
            ]),
            num("Displ Tolerance", "safe.case.cracked", D::None),
            num("Max Iterations", "safe.case.cracked", D::None),
            F::ignore("Design Type", "safe.case.design-type", "design only"),
            F::ignore("User Design Type", "safe.case.design-type", "design only"),
        ],
    ),
    tab(
        "LOAD COMBINATION DEFINITIONS",
        "safe.combo",
        &[
            txt("Name", "safe.combo"),
            txt("Type", "safe.combo").with(&[
                V::map("Linear Add"),
                V::map("Envelope"),
                V::map("SRSS"),
                V::drop(
                    "Absolute Add",
                    "safe.combo.type",
                    "a combination type OSAB lacks: left out",
                ),
                V::drop(
                    "Range Add",
                    "safe.combo.type",
                    "a combination type OSAB lacks: left out",
                ),
            ]),
            txt("Load Name", "safe.combo"),
            num("SF", "safe.combo", D::None),
            F::ignore(
                "Is Auto",
                "safe.combo.auto",
                "made by the design combinations of the program that wrote the file: kept as given",
            ),
        ],
    ),
    tab(
        "MASS SOURCE DEFINITION",
        "safe.mass-source",
        &[
            txt("Name", "safe.mass-source"),
            yes_no("Source Self Mass?", "safe.mass-source"),
            yes_no("Source Added Mass?", "safe.mass-source"),
            txt("Source Load Patterns?", "safe.mass-source.loads").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.mass-source.loads",
                    "mass from load patterns: their rows are not yet known, so the loads' mass is left out",
                ),
            ]),
            yes_no("Include Lateral Mass?", "safe.mass-source"),
            yes_no("Include Vertical Mass?", "safe.mass-source"),
            yes_no("Lump Mass?", "safe.mass-source"),
            yes_no("Is Default", "safe.mass-source"),
            txt("Move Mass Centroid?", "safe.mass-source.move").with(&[
                V::map("No"),
                V::drop(
                    "Yes",
                    "safe.mass-source.move",
                    "moved mass centroids: the mass stays where it is",
                ),
            ]),
            // How far a moved mass centroid moves (read with "Move Mass Centroid?"; SAFE 23.3.2 writes them).
            F::ignore(
                "Move Ratio X",
                "safe.mass-source.move-ratio",
                "how far a moved mass centroid moves: read with Move Mass Centroid?",
            ),
            F::ignore(
                "Move Ratio Y",
                "safe.mass-source.move-ratio",
                "how far a moved mass centroid moves: read with Move Mass Centroid?",
            ),
        ],
    ),
    tab(
        "ANALYSIS OPTIONS - AUTOMATIC MESH SETTINGS FOR FLOORS",
        "safe.mesh.floor",
        &[
            txt("Mesh Option", "safe.mesh.floor").with(&[V::map("General"), V::map("Rectangular")]),
            num("Maximum Mesh Size", "safe.mesh.floor", D::Length),
            txt("Use Localized Meshing", "safe.mesh.floor.options").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "safe.mesh.floor.options",
                    "OSAB's floor mesh is always localized and merges joints",
                ),
            ]),
            txt("Merge Joints", "safe.mesh.floor.options").with(&[
                V::map("Yes"),
                V::drop(
                    "No",
                    "safe.mesh.floor.options",
                    "OSAB's floor mesh is always localized and merges joints",
                ),
            ]),
        ],
    ),
    tab(
        "ANALYSIS OPTIONS - AUTOMATIC RECTANGULAR MESH OPTIONS FOR WALLS",
        "safe.mesh.wall",
        &[num("Maximum Mesh Size", "safe.mesh.wall", D::Length)],
    ),
    // The bars of cracked cases: Quick (top and bottom bars everywhere) or User and Designed (the least ratio;
    // with designed bars the program designs the floors itself).
    tab(
        "ANALYSIS OPTIONS - CRACKING ANALYSIS OPTIONS",
        "safe.cracking-options",
        &[
            txt("Reinforcement Source", "safe.cracking-options")
                .with(&[V::map("Quick"), V::map("User and Designed")]),
            txt("Top Bar Size", "safe.cracking-options"),
            num("Top Bar Spacing", "safe.cracking-options", D::Length),
            txt("Bottom Bar Size", "safe.cracking-options"),
            num("Bottom Bar Spacing", "safe.cracking-options", D::Length),
            num("Minimum Tension Ratio", "safe.cracking-options", D::None),
            num("Minimum Compression Ratio", "safe.cracking-options.compression", D::None),
        ],
    ),
    // Tables taken as a whole.
    whole(
        "OPTIONS - COLORS - DISPLAY",
        "safe.colors",
        Status::Ignore(DISPLAY_ONLY),
    ),
    whole(
        "OPTIONS - COLORS - OUTPUT",
        "safe.colors",
        Status::Ignore(DISPLAY_ONLY),
    ),
    whole(
        "PREFERENCES - GRAPHICS",
        "safe.graphics",
        Status::Ignore(DISPLAY_ONLY),
    ),
    whole(
        "MISCELLANEOUS OPTIONS",
        "safe.misc-options",
        Status::Ignore(DISPLAY_ONLY),
    ),
    tab(
        "PROJECT INFORMATION",
        "safe.project-info",
        &[
            txt("Project Name", "safe.project-info.title"),
            F::ignore("Company Name", "safe.project-info", PROJECT_TEXT),
            F::ignore("Client Name", "safe.project-info", PROJECT_TEXT),
            F::ignore("Project Number", "safe.project-info", PROJECT_TEXT),
            F::ignore("Model Name", "safe.project-info", PROJECT_TEXT),
            F::ignore("Model Description", "safe.project-info", PROJECT_TEXT),
            F::ignore("Revision Number", "safe.project-info", PROJECT_TEXT),
            F::ignore("Frame Type", "safe.project-info", PROJECT_TEXT),
            F::ignore("Engineer", "safe.project-info", PROJECT_TEXT),
            F::ignore("Checker", "safe.project-info", PROJECT_TEXT),
            F::ignore("Supervisor", "safe.project-info", PROJECT_TEXT),
            F::ignore("Issue Code", "safe.project-info", PROJECT_TEXT),
            F::ignore("Design Code", "safe.project-info", PROJECT_TEXT),
        ],
    ),
    whole(
        "ANALYSIS OPTIONS - SAPFIRE OPTIONS",
        "safe.solver-options",
        Status::Ignore("solver settings: results unchanged"),
    ),
    whole(
        "ANALYSIS OPTIONS - DESIGN AND RESPONSE RECOVERY OPTIONS",
        "safe.recovery-options",
        Status::Ignore("solver settings: results unchanged"),
    ),
    whole(
        "COMPOSITE BEAM DESIGN PREFERENCES - AISC 360-16",
        "safe.design.composite",
        Status::Ignore(DESIGN_ONLY),
    ),
    whole(
        "COMPOSITE BEAM DESIGN PREFERENCES - AISC 360-22",
        "safe.design.composite",
        Status::Ignore(DESIGN_ONLY),
    ),
    whole(
        "CONCRETE DESIGN PREFERENCES - ACI 318-14",
        "safe.design.concrete",
        Status::Ignore(SLAB_PREFERENCES),
    ),
    // SAFE 23.3.2's default code (its own texts, 2026-11-20).
    whole(
        "CONCRETE DESIGN PREFERENCES - ACI 318-25",
        "safe.design.concrete",
        Status::Ignore(SLAB_PREFERENCES),
    ),
    whole(
        "CONCRETE BEAM OVERWRITES - ACI 318-14",
        "safe.design.beam-overwrites",
        Status::Ignore(DESIGN_ONLY),
    ),
    whole(
        "CONCRETE SLAB DESIGN OVERWRITES - PUNCHING SHEAR - GENERAL",
        "safe.design.punching",
        Status::Ignore(DESIGN_ONLY),
    ),
    // Written by SAFE 23.3.2 into a new model (measured 2026-11-21, checks/safe_spellings.cs).
    whole(
        "CONCRETE BEAM OVERWRITES - ACI 318-25",
        "safe.design.beam-overwrites",
        Status::Ignore(DESIGN_ONLY),
    ),
    whole(
        "LINK PROPERTY DEFINITIONS - LINEAR",
        "safe.links",
        Status::Ignore("link definitions: no effect while no link uses them"),
    ),
    whole(
        "CONCRETE SLAB DESIGN OVERWRITES - FINITE ELEMENT BASED",
        "safe.design.slab-overwrites",
        Status::Ignore(DESIGN_ONLY),
    ),
    whole(
        "CONCRETE SLAB DESIGN LOAD COMBINATION DATA",
        "safe.design.combos",
        Status::Ignore("design combinations (cracked floors: task S3)"),
    ),
    whole(
        "CONCRETE FRAME DESIGN LOAD COMBINATION DATA",
        "safe.design.combos",
        Status::Ignore("design combinations (cracked floors: task S3)"),
    ),
    whole(
        "AREA ASSIGNMENTS - SUMMARY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "FRAME ASSIGNMENTS - SUMMARY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "JOINT ASSIGNMENTS - SUMMARY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "LOAD CASE DEFINITIONS - SUMMARY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "AREA SECTION PROPERTY DEFINITIONS - SUMMARY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "FRAME SECTION PROPERTY DEFINITIONS - SUMMARY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "MATERIAL LIST BY OBJECT TYPE",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
    whole(
        "MATERIAL LIST BY SECTION PROPERTY",
        "safe.summary",
        Status::Ignore(SUMMARY),
    ),
];

/// Load directions of frame and area loads (local directions: a later task, check their spelling).
/// The program's load directions (measured 2026-11-21, `checks/safe_spellings.cs`): `Global-X`, `Global-Y` and
/// `Gravity` (a +Z load is written as gravity with the value negated); projected loads are not converted.
const LOAD_DIRECTIONS: &[V] = &[
    V::map("Gravity"),
    V::map("Global-X"),
    V::map("Global-Y"),
    V::drop("Global-X Proj", "safe.load.projected", PROJECTED),
    V::drop("Global-Y Proj", "safe.load.projected", PROJECTED),
    V::drop("Gravity Proj", "safe.load.projected", PROJECTED),
];

const PROJECTED: &str = "a load per projected length: the load is left out";

pub fn table(name: &str) -> Option<&'static TableRule> {
    TABLES.iter().find(|t| t.table == name)
}

/// The place of a table in the reading order ([`TABLES`]); unknown tables last.
pub fn rank(name: &str) -> usize {
    TABLES
        .iter()
        .position(|t| t.table == name)
        .unwrap_or(TABLES.len())
}
