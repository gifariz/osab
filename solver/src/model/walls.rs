use crate::axes::Vec3;
use crate::model::Id;

/// Pier or spandrel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pier,
    Spandrel,
}

/// A pier or spandrel found from the objects: its label and story, the direction found from its
/// objects, and its members as analysis elements.
#[derive(Debug, Clone)]
pub struct WallSection {
    pub kind: Kind,
    pub label: Id,
    pub story: String,
    /// Pier: local axis 2; spandrel: the plan direction its two cuts lie across.
    pub dir: Vec3,
    pub areas: Vec<Id>,
    pub frames: Vec<Id>,
    /// Spandrel: joints above this height (the highest story level) give no force.
    pub roof: f64,
}
