use serde::Deserialize;

use osab_solver::{Error, Id};

use super::{metres, properties_in, SectionProps, Shape};

/// The `section` command: a shape (with the materials of the model it belongs to) to its properties.
#[derive(Debug, Clone, Deserialize)]
pub struct SectionRequest {
    pub shape: Shape,
    #[serde(default)]
    pub materials: Vec<osab_solver::model::Material>,
    /// The model's length unit (a list section's numbers are converted to it); missing = m.
    #[serde(default)]
    pub length: Option<String>,
}

pub fn section_value(v: serde_json::Value) -> Result<SectionProps, osab_solver::api::ErrorReport> {
    let req: SectionRequest = serde_json::from_value(v).map_err(Error::Json)?;
    let material = |id: &Id| {
        req.materials
            .iter()
            .find(|x| &x.id == id)
            .map(|x| (x.e, x.shear_modulus(), x.weight))
    };
    Ok(properties_in(
        &req.shape,
        &material,
        metres(req.length.as_deref().unwrap_or("m")),
    )?)
}

/// The `section_list` command: the steel list's names and types, for picking one.
pub fn section_list() -> Vec<(&'static str, &'static str)> {
    crate::aisc::list()
        .iter()
        .map(|s| (s.name.as_str(), s.kind.as_str()))
        .collect()
}
