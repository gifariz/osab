use crate::model::{Id, Model, CASE_SET_FORMAT, MEMORY_FORMAT, MODEL_FORMAT, NONLINEAR_FORMAT};
use crate::Error;
use std::collections::HashMap;

mod acceptance;
mod areas;
mod cases;
mod drawn;
mod fast_history;
mod history;
pub(crate) use history::check_function;
mod labels;
mod large;
mod loads;
mod members;
mod nonlinear;
mod patterns;
mod properties;
mod seismic;
mod settings;
pub(crate) mod spectrum;
mod stages;
mod time;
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
    /// something this version does not know. So is a file that uses a format-2 field but says an older
    /// format (or none): a file is written as format 2 when it uses one (see [`MODEL_FORMAT`]); the same for
    /// format 3 and its fields (the case set).
    pub fn check_format(&self) -> Result<(), Error> {
        if self.version.is_none_or(|v| v < MEMORY_FORMAT) {
            if let Some(field) = self.format_5_field() {
                return Err(Error::Invalid(format!(
                    "{field}: this field needs file format {MEMORY_FORMAT}, but the file says {}: set \"version\": {MEMORY_FORMAT}",
                    match self.version {
                        Some(v) => format!("file format {v}"),
                        None => "no file format".into(),
                    }
                )));
            }
        }
        if self.version.is_none_or(|v| v < CASE_SET_FORMAT) {
            if let Some(field) = self.format_3_field() {
                return Err(Error::Invalid(format!(
                    "{field}: this field needs file format {CASE_SET_FORMAT}, but the file says {}: set \"version\": {CASE_SET_FORMAT}",
                    match self.version {
                        Some(v) => format!("file format {v}"),
                        None => "no file format".into(),
                    }
                )));
            }
        }
        match self.version {
            Some(v) if v > MODEL_FORMAT => Err(Error::Invalid(format!(
                "this file was made by a newer OSAB (file format {v}); this version reads file format {MODEL_FORMAT} and older: update OSAB"
            ))),
            v if v.unwrap_or(0) < NONLINEAR_FORMAT => match self.format_2_field() {
                Some(field) => Err(Error::Invalid(format!(
                    "{field}: this field needs file format {NONLINEAR_FORMAT}, but the file says {}: set \"version\": {NONLINEAR_FORMAT}",
                    match v {
                        Some(v) => format!("file format {v}"),
                        None => "no file format".into(),
                    }
                ))),
                None => Ok(()),
            },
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
        self.check_stages()?;
        self.check_cases(&nodes, &cases, &patterns, &combos)?;
        self.check_monitors()?;
        self.check_stories()?;
        self.check_loads(&areas, &nodes, &frames)?;
        // The nonlinear fields last, so a model without them gives the same first message as before.
        self.check_nonlinear(&patterns)?;
        // The time fields after them.
        self.check_history(&patterns)?;
        // Acceptance fields last (not analysis input).
        self.check_acceptance()?;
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
