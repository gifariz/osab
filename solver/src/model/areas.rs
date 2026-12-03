use crate::model::{is_false, is_true, is_zero, yes, AreaModifiers, Id};
use serde::{Deserialize, Serialize};

/// Shell type of an area section, named by the usual shell types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShellType {
    /// Membrane + thin-plate (Kirchhoff, DKQ) bending.
    ShellThin,
    /// Membrane + thick-plate (Mindlin) bending (elements/shell_thick.rs).
    ShellThick,
    /// In-plane forces and the drilling moment only.
    Membrane,
}

/// Area section: shell type, material and thickness (membrane thickness = bending thickness).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreaSection {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: ShellType,
    pub material: Id,
    pub thickness: f64,
    /// Property type (slab or wall): a label for users and design; it changes no result (an area is a floor
    /// or a wall by its slope). Missing in older files: the app gives one from the areas using the section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_type: Option<AreaPropertyType>,
    /// Slab type, used by the mesh step where floors overlap: a Drop wins over a Slab. Slab sections only
    /// (see [`AreaSection::slab_kind`]).
    #[serde(default, skip_serializing_if = "SlabType::is_slab")]
    pub slab_type: SlabType,
    /// Shell property modifiers of the section; times the area object's own. A Stiff section
    /// uses [`AreaModifiers::STIFF`] instead (fixed values, applied at analysis).
    #[serde(default, skip_serializing_if = "AreaModifiers::is_one")]
    pub modifiers: AreaModifiers,
    /// *Use special one-way load distribution* (Membrane only): a Membrane floor's vertical
    /// loads go to its panels' edges as strips along local axis 1, half of each strip to each end,
    /// instead of two-way (docs/elements/ONE_WAY_LOAD.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub one_way: bool,
    /// Deck sections only (property type Deck): the deck's geometry and materials. A deck is always a
    /// one-way Membrane floor; `material` is the fill's concrete and `thickness` the total depth (slab depth +
    /// rib depth), for display: its weight and in-plane stiffness come from here (see [`Deck`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck: Option<Deck>,
    /// *Include automatic stiff zone* (wall sections): the mesh step adds a Stiff area in the floor along
    /// the top edge of each wall with this section, the wall's length by its thickness
    /// (docs/elements/STIFF_ZONE.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stiff_zone: bool,
}

/// Property type of an area section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AreaPropertyType {
    Slab,
    Deck,
    Wall,
}

/// Deck type: concrete on a steel deck, the steel deck alone, or a solid slab analysed as a deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeckType {
    Filled,
    Unfilled,
    Solid,
}

/// A deck section's data (lengths in the model's units; `unit_weight` is the steel deck's weight per area).
/// The ribs run along the area's local axis 1, the span direction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Deck {
    #[serde(rename = "type")]
    pub kind: DeckType,
    /// The steel deck's material.
    pub steel: Id,
    /// Concrete depth above the ribs (filled), or the slab's depth (solid).
    #[serde(default)]
    pub slab_depth: f64,
    #[serde(default)]
    pub rib_depth: f64,
    #[serde(default)]
    pub rib_width_top: f64,
    #[serde(default)]
    pub rib_width_bottom: f64,
    /// Rib spacing, centre to centre.
    #[serde(default)]
    pub rib_spacing: f64,
    /// The steel deck's thickness for in-plane shear (an unfilled deck's membrane thickness).
    #[serde(default)]
    pub shear_thickness: f64,
    #[serde(default)]
    pub unit_weight: f64,
}

impl Deck {
    /// Concrete volume per unit area: the slab above the ribs plus the ribs (their mean width over the
    /// spacing); none on an unfilled deck.
    pub fn concrete_per_area(&self) -> f64 {
        match self.kind {
            DeckType::Filled => {
                self.slab_depth
                    + self.rib_depth * 0.5 * (self.rib_width_top + self.rib_width_bottom)
                        / self.rib_spacing
            }
            DeckType::Solid => self.slab_depth,
            DeckType::Unfilled => 0.0,
        }
    }

    /// The deck's total depth: slab depth + rib depth.
    pub fn total_depth(&self) -> f64 {
        match self.kind {
            DeckType::Solid => self.slab_depth,
            _ => self.slab_depth + self.rib_depth,
        }
    }
}

impl AreaSection {
    /// The slab type the analysis uses: a wall or deck section has none (a plain Slab).
    pub fn slab_kind(&self) -> SlabType {
        match self.property_type {
            Some(AreaPropertyType::Wall | AreaPropertyType::Deck) => SlabType::Slab,
            _ => self.slab_type,
        }
    }

    /// The material and thickness the shell element is analysed with. A deck acts as a Membrane of the
    /// concrete above its ribs (filled), of its slab (solid), or of its steel's shear thickness (unfilled).
    pub fn analysed(&self) -> (&Id, f64) {
        match &self.deck {
            Some(d) => match d.kind {
                DeckType::Filled | DeckType::Solid => (&self.material, d.slab_depth),
                DeckType::Unfilled => (&d.steel, d.shear_thickness),
            },
            None => (&self.material, self.thickness),
        }
    }
}

/// Slab types that decide who wins where floor objects overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlabType {
    #[default]
    Slab,
    /// A drop panel: wins over a Slab where they overlap, whatever their sizes.
    Drop,
    /// Stiff slab (rigid zones over columns and walls): bending stiffness 100 times the
    /// section's, membrane and transverse shear unchanged (docs/elements/STIFF_AREA.md).
    Stiff,
}

impl SlabType {
    pub fn is_slab(&self) -> bool {
        *self == SlabType::Slab
    }
}

/// An area object. The solver analyses flat, convex quadrilaterals and triangles;
/// the mesh step turns any flat polygon (and openings) into those. Local axes follow the common rule (see
/// [`crate::axes::area_axes`]); `angle` rotates local 1 and 2 about local 3, in degrees.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Area {
    pub id: Id,
    pub nodes: Vec<Id>,
    /// Area section (none for an opening).
    #[serde(default)]
    pub section: Id,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// An opening: cuts a hole in the floor or wall it lies in.
    #[serde(default, skip_serializing_if = "is_false")]
    pub opening: bool,
    /// Mesh option of this area (mesh step); missing = the model's settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<AreaMesh>,
    /// "Add restraints on edge if corners have restraints" (mesh step): mesh joints on an edge
    /// whose two corners have the same restraints get them too. Missing = on for walls, off for floors
    /// (the defaults).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_restraints: Option<bool>,
    /// A stored mesh (user mesh): the mesh step uses these elements as they are instead of
    /// meshing the area, and divides its neighbours' shared edges at their joints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_mesh: Option<UserMesh>,
    /// Shell property modifiers of this object; times its section's. The mesh step gives them to
    /// the area's elements.
    #[serde(default, skip_serializing_if = "AreaModifiers::is_one")]
    pub modifiers: AreaModifiers,
    /// Rigid diaphragm of this area: all its joints (its mesh joints too) join it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diaphragm: Option<Id>,
    /// Insertion point: where the shell's mid-plane sits relative to the plane of its joints; missing =
    /// the middle. The mesh step gives it to the area's elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insertion: Option<AreaInsertion>,
    /// Area spring property over this area (one of `area_spring_props`). The mesh step gives it to
    /// the area's elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_spring: Option<Id>,
    /// Pier label (one of `pier_labels`); used on vertical walls only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pier: Option<Id>,
    /// Spandrel label (one of `spandrel_labels`); used on vertical walls only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spandrel: Option<Id>,
    /// Consider in cracked load cases: `false` keeps this floor at its full stiffness there; missing =
    /// yes for every floor that can crack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cracking: Option<bool>,
    /// Shell load set (one of `shell_load_sets`): its loads act on this area, downward, in their patterns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_set: Option<Id>,
}

/// Which face of a shell lies on the plane of its joints (its cardinal point).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AreaCardinal {
    /// The +3 face: the mid-plane sits half the thickness along -3.
    Top,
    #[default]
    Middle,
    /// The -3 face: the mid-plane sits half the thickness along +3.
    Bottom,
}

/// Insertion point of an area: its cardinal point and whether the offset changes the stiffness.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct AreaInsertion {
    #[serde(default)]
    pub point: AreaCardinal,
    /// The stiffness follows the offset (rigid arms from the joints to the mid-plane: membrane and
    /// bending couple). Off (the default), the offset moves the drawing only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub transform: bool,
}

/// A mesh stored on an area: joint coordinates and elements (3 or 4 indices into `joints`, in order
/// round the element).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserMesh {
    pub joints: Vec<[f64; 3]>,
    pub elements: Vec<Vec<usize>>,
}

impl Area {
    /// A null area (no section and not an opening, property "None"): no stiffness, no
    /// elements, does not cut the mesh; its loads go to the floor elements under it.
    pub fn is_null(&self) -> bool {
        self.section.is_empty() && !self.opening
    }
}

/// Angle limits for object types (*Preferences - Tolerance*), in degrees: a frame within `column`
/// of vertical is a column, within `beam_floor` of horizontal a beam, else a brace; an area sloping less
/// than `beam_floor` is a floor, else a wall.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AngleLimits {
    #[serde(default = "AngleLimits::default_column")]
    pub column: f64,
    #[serde(default = "AngleLimits::default_beam_floor")]
    pub beam_floor: f64,
}

impl AngleLimits {
    fn default_column() -> f64 {
        1.0
    }
    fn default_beam_floor() -> f64 {
        20.0
    }
}

impl Default for AngleLimits {
    fn default() -> Self {
        AngleLimits {
            column: Self::default_column(),
            beam_floor: Self::default_beam_floor(),
        }
    }
}

/// Auto-mesh settings of a model: `"off"`, or the settings (missing fields = the defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MeshSetting {
    Word(MeshWord),
    Auto(MeshSettings),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MeshWord {
    /// Older files: every area is set to no mesh (one element each); frames are still split.
    Off,
}

/// Floor mesh types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FloorMesh {
    /// Equal grids on rectangular regions (cut at beams and walls), a quad-dominant mesh elsewhere.
    #[default]
    General,
    /// Lines along the local axes through key points; cells clipped by the edges.
    Rectangular,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshSettings {
    #[serde(default)]
    pub floor: FloorMesh,
    /// Approximate maximum element size of floors and walls (missing = 1.25 m, in model units).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_size: Option<f64>,
    /// Smaller elements near openings and re-entrant corners, in the irregular regions of a General
    /// floor mesh only (not four-sided regions, which keep
    /// their equal grid). Missing = on.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub refine: bool,
}

impl Default for MeshSettings {
    fn default() -> Self {
        MeshSettings {
            floor: FloorMesh::General,
            floor_size: None,
            wall_size: None,
            refine: true,
        }
    }
}

/// Mesh option of one area: `"none"` (one element, 3 or 4 corners) or its own size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AreaMesh {
    Word(AreaMeshWord),
    Size { size: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AreaMeshWord {
    None,
}

/// A joint lying on an edge of an area (between two of its corners, not at one), tied to that edge
/// (an edge constraint).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeConstraint {
    pub area: Id,
    /// The two corners of the edge (consecutive corners of the area, either order).
    pub edge: [Id; 2],
    pub node: Id,
}
