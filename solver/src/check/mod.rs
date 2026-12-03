use crate::model::{Id, Model, MODEL_FORMAT};
use crate::Error;
use std::collections::HashMap;

mod areas;
mod cases;
mod labels;
mod loads;
mod members;
mod patterns;
mod properties;
mod seismic;
mod settings;
pub(crate) mod spectrum;
mod wind;

type Index<'a, T> = HashMap<&'a Id, &'a T>;

fn bad(message: String) -> Result<(), Error> {
    Err(Error::Invalid(message))
}

impl Model {
    pub fn from_json(text: &str) -> Result<Model, Error> {
        let model: Model = serde_json::from_str(text)?;
        model.validate()?;
        Ok(model)
    }

    /// Checks references, sizes and property values. Returns the first problem found.
    /// A file from a newer OSAB (a format version above `MODEL_FORMAT`) is refused: its fields may mean
    /// something this version does not know.
    pub fn check_format(&self) -> Result<(), Error> {
        match self.version {
            Some(v) if v > MODEL_FORMAT => Err(Error::Invalid(format!(
                "this file was made by a newer OSAB (file format {v}); this version reads file format {MODEL_FORMAT} and older: update OSAB"
            ))),
            _ => Ok(()),
        }
    }

    pub fn validate(&self) -> Result<(), Error> {
        self.check_format()?;
        self.check_settings()?;
        let nodes = unique("node", self.nodes.iter().map(|n| (&n.id, n)))?;
        let frames = unique("frame", self.frames.iter().map(|e| (&e.id, e)))?;
        let materials = unique("material", self.materials.iter().map(|m| (&m.id, m)))?;
        let sections = unique("section", self.sections.iter().map(|s| (&s.id, s)))?;
        let cases = unique("load case", self.load_cases.iter().map(|c| (&c.id, c)))?;
        let patterns = unique(
            "load pattern",
            self.load_patterns.iter().map(|p| (&p.id, p)),
        )?;
        self.check_patterns(&patterns)?;
        let combos = unique(
            "load combination",
            self.load_combinations.iter().map(|c| (&c.id, c)),
        )?;
        self.check_combinations(&cases, &combos)?;
        self.check_nodes_and_sections()?;
        self.check_frames(&nodes, &materials, &sections)?;
        self.check_supports_and_springs(&nodes)?;
        self.check_links(&frames, &nodes)?;
        let area_sections = unique(
            "area section",
            self.area_sections.iter().map(|s| (&s.id, s)),
        )?;
        self.check_area_sections(&materials)?;
        let areas = unique("area", self.areas.iter().map(|a| (&a.id, a)))?;
        self.check_areas(&nodes, &frames, &areas, &area_sections)?;
        self.check_cases(&nodes, &cases, &patterns, &combos)?;
        self.check_stories()?;
        self.check_loads(&areas, &nodes, &frames)?;
        Ok(())
    }
}

/// Builds an id -> item map, failing on the first duplicate id.
pub(crate) fn unique<'a, T>(
    what: &str,
    items: impl Iterator<Item = (&'a Id, &'a T)>,
) -> Result<HashMap<&'a Id, &'a T>, Error> {
    let mut map = HashMap::new();
    for (id, item) in items {
        if map.insert(id, item).is_some() {
            return Err(Error::Invalid(format!("duplicate {what} id {id}")));
        }
    }
    Ok(map)
}
