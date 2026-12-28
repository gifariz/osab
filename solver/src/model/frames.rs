use crate::model::{is_false, is_zero, FrameHinge, FrameModifiers, Id, NonprismaticPart};
use crate::model::{length, Node};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FrameKind {
    Frame,
    Truss,
}

/// Output stations along a frame: its clear part's two ends and that part divided into equal pieces, no longer
/// than `max_spacing` or into `min_number` stations (2 at least: the ends). Where the results are reported:
/// `crate::recovery::stations`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStations {
    MaxSpacing(f64),
    MinNumber(usize),
}

impl crate::model::Model {
    /// The default station spacing of a beam: 0.5 m, or 24 in in a model in inches or feet, in the model's
    /// length unit.
    pub fn beam_station_spacing(&self) -> f64 {
        let metres = match self.units.length.as_str() {
            "in" | "ft" => 24.0 * 0.0254,
            _ => 0.5,
        };
        metres / self.units.metres()
    }

    /// The output stations a frame between joints `a` and `b` has when it has none of its own: a beam (by
    /// the angle limits) at most [`Self::beam_station_spacing`] apart, a column or a brace 3 stations.
    pub fn default_output_stations(&self, a: &Node, b: &Node) -> OutputStations {
        let lim = self.angle_limits();
        let slope = (b.z - a.z)
            .abs()
            .atan2((b.x - a.x).hypot(b.y - a.y))
            .to_degrees();
        let column = 90.0 - slope < lim.column - 1e-9;
        let beam = !column && slope < lim.beam_floor - 1e-9;
        if beam {
            OutputStations::MaxSpacing(self.beam_station_spacing())
        } else {
            OutputStations::MinNumber(3)
        }
    }
}

impl OutputStations {
    /// The stations from `start` to `end` along an element (its clear part), in order, the ends included.
    pub fn stations(&self, start: f64, end: f64) -> Vec<f64> {
        let len = end - start;
        let parts = match *self {
            OutputStations::MaxSpacing(s) => ((len / s) - 1e-9).ceil().max(1.0) as usize,
            OutputStations::MinNumber(n) => n.max(2) - 1,
        };
        (0..=parts)
            .map(|k| {
                if k == parts {
                    end
                } else {
                    start + len * k as f64 / parts as f64
                }
            })
            .collect()
    }
}

/// A frame object: a frame or truss member between two joints. A frame with no
/// section is a null frame (section "None"): no stiffness, no element; the mesh step uses it as a
/// floor meshing line and passes its loads to the floor along it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: FrameKind,
    pub nodes: [Id; 2],
    #[serde(default, skip_serializing_if = "Id::is_empty")]
    pub material: Id,
    #[serde(default, skip_serializing_if = "Id::is_empty")]
    pub section: Id,
    /// Rotation of local axes 2 and 3 about local axis 1, in degrees.
    #[serde(default)]
    pub angle: f64,
    /// *Include in mesh* (floor meshing option, mesh step): missing = yes (*Program
    /// Determined*): floors are meshed along the frame. `false`: they are not, and the frame is tied to
    /// the floor elements where it crosses their edges (edge constraints), e.g. for a stiffener.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_mesh: Option<bool>,
    /// Frame property modifiers of this object; times its section's.
    #[serde(default, skip_serializing_if = "FrameModifiers::is_one")]
    pub modifiers: FrameModifiers,
    /// End releases (*Assign > Frame > Releases*): end forces that are zero at end i and j.
    #[serde(default, skip_serializing_if = "Releases::is_none")]
    pub releases: Releases,
    /// End length offsets (*Assign > Frame > End Length Offsets*): automatic from the frames
    /// meeting at the ends, or given lengths; missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_offsets: Option<EndOffsets>,
    /// Rigid-zone factor (0 to 1): the part of each end offset that is rigid in bending and
    /// shear. The default is 0 (offsets then only move the output stations and the self-weight).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rigid_zone: f64,
    /// Output stations of the frame ([`OutputStations`]): where its results are reported (a number once along
    /// the whole frame, a spacing per analysis piece and point load; `crate::recovery::stations`); missing: a beam at most 0.5 m apart
    /// (24 in in a model in inches or feet), a column or a brace 3 stations. A cracked case designs and cracks
    /// a concrete beam element partly inside an end offset at the station nearest its middle when they are
    /// given (per element, `engine::cracked_floors`); missing: the middle of its clear part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_stations: Option<OutputStations>,
    /// Set by the mesh step on the pieces of a frame it split: the frame object. A frame
    /// object's mass (and the mass of its loads) at the object's own two ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<Id>,
    /// Insertion point: where the section sits relative to the line of the joints; missing = the
    /// centroid on that line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insertion: Option<FrameInsertion>,
    /// Line spring property along this frame (one of `line_spring_props`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_spring: Option<Id>,
    /// Pier label (one of `pier_labels`); used on vertical frames only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pier: Option<Id>,
    /// Spandrel label (one of `spandrel_labels`); used on horizontal frames only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spandrel: Option<Id>,
    /// Consider in cracked load cases (a concrete beam, with the cracking settings' `crack_beams`): `true`
    /// cracks it there, `false` keeps it at its full stiffness. Missing = no from file format 4 on, yes in older
    /// files ([`Model::cracking_by_default`]).
    ///
    /// [`Model::cracking_by_default`]: crate::model::Model::cracking_by_default
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cracking: Option<bool>,
    /// A piece of a nonprismatic object (the mesh step's split): the part of the object's variation it
    /// carries. Missing: the whole variation over this frame's own clear length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonprismatic_part: Option<NonprismaticPart>,
    /// User-defined hinges assigned along this frame's clear length (file format 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hinges: Vec<FrameHinge>,
}

fn centroid_point() -> u8 {
    10
}

fn is_zero3(v: &[f64; 3]) -> bool {
    v.iter().all(|x| *x == 0.0)
}

/// Insertion point of a frame (*cardinal point*, mirrors, joint offsets). The cardinal points lie on the
/// box around the section in its local 2-3 plane: 1 to 9 from bottom left (-2 face, -3 side) to top
/// right (+2 face, +3 side), 10 the centroid, 11 the shear centre (the centroid for the doubly
/// symmetric sections here).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FrameInsertion {
    #[serde(default = "centroid_point")]
    pub point: u8,
    /// The section mirrored about its local 2 axis: the local-3 side of the offset flips, and so does the sign
    /// of the section's product of inertia I23 (an angle's legs turn with it).
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror2: bool,
    /// The section mirrored about its local 3 axis: the local-2 side of the offset flips, and so does the sign
    /// of I23 (mirrored about both axes, I23 keeps its sign).
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror3: bool,
    /// Joint offsets at end i and end j: from the joint to the cardinal point.
    #[serde(default, skip_serializing_if = "is_zero3")]
    pub offset_i: [f64; 3],
    #[serde(default, skip_serializing_if = "is_zero3")]
    pub offset_j: [f64; 3],
    /// The joint offsets are in global X, Y, Z (missing: local 1, 2, 3).
    #[serde(default, skip_serializing_if = "is_false")]
    pub global: bool,
    /// The stiffness follows the offsets (rigid arms from the joints to the element ends). Off (the
    /// default), the insertion point moves the drawing only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub transform: bool,
}

impl Default for FrameInsertion {
    fn default() -> Self {
        FrameInsertion {
            point: 10,
            mirror2: false,
            mirror3: false,
            offset_i: [0.0; 3],
            offset_j: [0.0; 3],
            global: false,
            transform: false,
        }
    }
}

impl FrameInsertion {
    /// The same insertion for the frame drawn the other way: the ends swap, and a local offset along 1
    /// changes sign.
    pub fn reversed(&self) -> FrameInsertion {
        let flip = |mut o: [f64; 3]| {
            if !self.global {
                o[0] = -o[0];
            }
            o
        };
        FrameInsertion {
            offset_i: flip(self.offset_j),
            offset_j: flip(self.offset_i),
            ..*self
        }
    }

    /// The insertion of the piece of the frame from fraction `t0` to `t1` of its length (mesh step):
    /// joint offsets in between follow a straight line from end i to end j; a local offset along 1
    /// stays at the frame's own ends.
    pub fn piece(&self, t0: f64, t1: f64) -> FrameInsertion {
        let at = |t: f64, end: bool| -> [f64; 3] {
            let mut o: [f64; 3] = std::array::from_fn(|k| {
                self.offset_i[k] + t * (self.offset_j[k] - self.offset_i[k])
            });
            if !self.global && !end {
                o[0] = 0.0;
            }
            o
        };
        FrameInsertion {
            offset_i: at(t0, t0 <= 0.0),
            offset_j: at(t1, t1 >= 1.0),
            ..*self
        }
    }

    /// The centroid's position relative to the cardinal point, in local 2 and 3, for a section box
    /// `depth` (along 2) by `width` (along 3) whose centroid and shear centre lie at `centroid` and
    /// `shear_centre` from the box's middle.
    pub fn centroid_from_point(
        &self,
        depth: f64,
        width: f64,
        centroid: [f64; 2],
        shear_centre: [f64; 2],
    ) -> [f64; 2] {
        let (mut d2, mut d3) = match self.point {
            1..=9 => {
                let (row, col) = ((self.point - 1) / 3, (self.point - 1) % 3);
                // Row 0 = bottom (-2 face), column 0 = left (-3 side): the box's middle lies towards +2, +3.
                (
                    (1.0 - row as f64) * depth / 2.0 + centroid[0],
                    (1.0 - col as f64) * width / 2.0 + centroid[1],
                )
            }
            11 => (centroid[0] - shear_centre[0], centroid[1] - shear_centre[1]),
            _ => (0.0, 0.0),
        };
        if self.mirror3 {
            d2 = -d2;
        }
        if self.mirror2 {
            d3 = -d3;
        }
        [d2, d3]
    }
}

/// End length offsets of a frame: `"auto"` (*Automatic from Connectivity*) or lengths at end i and
/// end j (end order).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EndOffsets {
    Auto(AutoWord),
    Lengths { i: f64, j: f64 },
}

/// The word `"auto"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoWord {
    Auto,
}

/// An end force a frame release sets to zero, by name (local axes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Release {
    P,
    V2,
    V3,
    T,
    M2,
    M3,
}

impl Release {
    /// Index in a frame end's local DOFs (u1 u2 u3 r1 r2 r3).
    pub fn dof(self) -> usize {
        self as usize
    }
}

/// End releases of a frame, at end i and end j (end order).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Releases {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub i: Vec<Release>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub j: Vec<Release>,
}

impl Releases {
    pub fn is_none(&self) -> bool {
        self.i.is_empty() && self.j.is_empty()
    }

    /// Released local DOFs of the 12 (end i, then end j).
    pub fn mask(&self) -> [bool; 12] {
        let mut m = [false; 12];
        for r in &self.i {
            m[r.dof()] = true;
        }
        for r in &self.j {
            m[6 + r.dof()] = true;
        }
        m
    }

    /// The same releases with the ends swapped (for a frame turned to the end order).
    pub fn swapped(&self) -> Releases {
        Releases {
            i: self.j.clone(),
            j: self.i.clone(),
        }
    }
}

impl Frame {
    /// A null frame (no section, "None").
    pub fn is_null(&self) -> bool {
        self.section.is_empty()
    }
}

/// The rule for which end of a newly drawn frame is end i: the end with the lower Z; if both ends
/// are at the same height, the lower X; if X is also equal, the lower Y.
/// Returns true when the frame as given (a -> b) must be reversed.
pub fn draw_order_reversed(a: &Node, b: &Node) -> bool {
    let tol = 1e-9 * length(a, b).max(1.0);
    for (pa, pb) in [(a.z, b.z), (a.x, b.x), (a.y, b.y)] {
        if (pa - pb).abs() > tol {
            return pb < pa;
        }
    }
    false
}
