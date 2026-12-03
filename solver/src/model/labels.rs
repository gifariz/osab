use crate::model::{is_false, Id};
use serde::{Deserialize, Serialize};

/// A pier label: a name and a colour for the app (missing = its own).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PierLabel {
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A spandrel label. `multi_story`: its walls and beams on every story make one spandrel (otherwise
/// one per story, each wall at the story level nearest its middle height).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpandrelLabel {
    pub id: Id,
    #[serde(default, skip_serializing_if = "is_false")]
    pub multi_story: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A group: a name, a colour for the app (missing = its own), and the objects in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Id>,
}
