use serde::{Deserialize, Serialize};

use osab_solver::Id;

/// A section shape. Dimensions in the model's length unit; `depth` along local 2, `width` along 3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// Solid rectangle (also a steel plate).
    Rectangle { depth: f64, width: f64 },
    /// I-section: the top flange `width` x `flange`, the web `web` thick; a bottom flange of its own
    /// size when given (else the same as the top).
    I {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom_width: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom_flange: Option<f64>,
    },
    /// Channel: web on the +3 side, flanges towards -3 (`mirror`: the other way).
    Channel {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror: bool,
    },
    /// Tee: flange at the top (+2 side; `mirror`: at the bottom).
    Tee {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror: bool,
    },
    /// Angle: the horizontal leg (`width`, `flange` thick) at the bottom, the vertical leg (`depth`,
    /// `web` thick) on the +3 side. `mirror2` flips it about local 2 (vertical leg on the -3 side),
    /// `mirror3` about local 3 (horizontal leg at the top).
    Angle {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror2: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror3: bool,
    },
    /// Two angles back to back `gap` apart, horizontal legs at the top (`mirror`: at the bottom);
    /// `width` is the whole width (both legs and the gap).
    DoubleAngle {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        gap: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror: bool,
    },
    /// Two channels back to back `gap` apart; `width` is the whole width.
    DoubleChannel {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        gap: f64,
    },
    /// Box (steel tube or concrete box): flanges `flange` thick (top and bottom), webs `web` thick.
    Box {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
    },
    /// Steel pipe.
    Pipe { diameter: f64, wall: f64 },
    /// Solid circle (also a steel rod).
    Circle { diameter: f64 },
    /// Concrete tee: the web `web` thick at the flange, `web_tip` at its tip (missing = the same).
    ConcreteTee {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        web_tip: Option<f64>,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror: bool,
    },
    /// Concrete L: like an angle, the vertical leg `web` thick at the corner and `web_tip` at its tip.
    ConcreteL {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        web_tip: Option<f64>,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror2: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        mirror3: bool,
    },
    /// Concrete pipe (its J from the ring itself, not the thin-wall polar moment of a steel pipe).
    ConcretePipe { diameter: f64, wall: f64 },
    /// Cross: a horizontal bar `width` x `flange` and a vertical bar `depth` x `web`, both centred.
    Cross {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
    },
    /// Trapezoid: `width` at the top, `bottom_width` at the bottom.
    Trapezoid {
        depth: f64,
        width: f64,
        bottom_width: f64,
    },
    /// Concrete-filled steel tube: the box in `material` (the frame's), filled with `fill`.
    FilledTube {
        depth: f64,
        width: f64,
        flange: f64,
        web: f64,
        material: Id,
        fill: Id,
    },
    /// Concrete-filled steel pipe.
    FilledPipe {
        diameter: f64,
        wall: f64,
        material: Id,
        fill: Id,
    },
    /// A steel I-section (`core`, an `i` shape) in a concrete rectangle of `encasement`.
    EncasedRectangle {
        depth: f64,
        width: f64,
        core: std::boxed::Box<Shape>,
        material: Id,
        encasement: Id,
    },
    /// A steel I-section in a concrete circle.
    EncasedCircle {
        diameter: f64,
        core: std::boxed::Box<Shape>,
        material: Id,
        encasement: Id,
    },
    /// A shape of the steel section list (`crate::aisc`) by its AISC name. `like`: the plain shape of its
    /// dimensions in the model's unit, kept for drawing (the numbers come from the list).
    Aisc {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        like: Option<std::boxed::Box<Shape>>,
    },
}

fn is_false(b: &bool) -> bool {
    !*b
}
