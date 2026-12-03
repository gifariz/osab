use osab_solver::model::Section;
use osab_solver::{Error, Id, Model};

use super::{bad, properties_in, SectionProps, Shape};

/// Metres per unit of a model length unit.
pub fn metres(length: &str) -> f64 {
    match length {
        "mm" => 0.001,
        "cm" => 0.01,
        "in" => 0.0254,
        "ft" => 0.3048,
        _ => 1.0,
    }
}

/// Fills in the numbers of every section with a shape (the mesh step's first job).
pub fn resolve(model: &Model) -> Result<std::borrow::Cow<'_, Model>, Error> {
    if model.sections.iter().all(|s| s.shape.is_none()) {
        return Ok(std::borrow::Cow::Borrowed(model));
    }
    let mut m = model.clone();
    let material = |id: &Id| {
        model
            .materials
            .iter()
            .find(|x| &x.id == id)
            .map(|x| (x.e, x.shear_modulus(), x.weight))
    };
    for s in &mut m.sections {
        let Some(raw) = &s.shape else { continue };
        let shape: Shape = serde_json::from_value(raw.clone())
            .map_err(|e| bad(format!("section {}: shape: {e}", s.id)))?;
        let p =
            properties_in(&shape, &material, metres(&model.units.length)).map_err(|e| match e {
                Error::Invalid(msg) => bad(format!("section {}: {msg}", s.id)),
                other => other,
            })?;
        apply(s, &p);
        if let Some(steel) = composite_material(&shape) {
            for f in model.frames.iter().filter(|f| f.section == s.id) {
                if &f.material != steel {
                    return Err(bad(format!(
                        "frame {}: section {} is transformed to material {steel}; give the frame that material",
                        f.id, s.id
                    )));
                }
            }
        }
    }
    Ok(std::borrow::Cow::Owned(m))
}

/// The steel material of a composite shape (the one it is transformed to).
fn composite_material(s: &Shape) -> Option<&Id> {
    match s {
        Shape::FilledTube { material, .. }
        | Shape::FilledPipe { material, .. }
        | Shape::EncasedRectangle { material, .. }
        | Shape::EncasedCircle { material, .. } => Some(material),
        _ => None,
    }
}

fn apply(s: &mut Section, p: &SectionProps) {
    s.A = p.A;
    s.I22 = p.I22;
    s.I33 = p.I33;
    s.I23 = p.I23;
    s.J = p.J;
    s.As2 = p.As2;
    s.As3 = p.As3;
    s.depth = Some(p.depth);
    s.width = Some(p.width);
    let off = p.centroid_offset;
    s.centroid_offset =
        (off[0].abs() > 1e-12 * p.depth || off[1].abs() > 1e-12 * p.width).then_some(off);
    s.self_weight = p.self_weight;
}
