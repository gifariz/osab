use crate::model::{is_zero, Id};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "MaterialFile")]
pub struct Material {
    pub id: Id,
    /// Young's modulus (an orthotropic material: e1; a file may leave it out then).
    #[serde(rename = "E")]
    pub e: f64,
    /// Shear modulus. If missing, computed from `nu`.
    #[serde(rename = "G", default, skip_serializing_if = "Option::is_none")]
    pub g: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nu: Option<f64>,
    /// Weight per unit volume (force / length^3), for self-weight; missing = 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub weight: f64,
    /// Material type (steel, concrete, other): a label with its own strengths; the analysis uses neither.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<MaterialType>,
    /// Steel yield and tensile strength, concrete compressive strength (stress); kept, not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fu: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fc: Option<f64>,
    /// Concrete modulus of rupture (stress) for cracked cases; missing = 4 sqrt(f'c) psi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fr: Option<f64>,
    /// Orthotropic moduli in the material axes, which are an area's local axes. Shells use e1, e2, u12, g12
    /// (plane stress) and g13, g23 (thick-plate shear); frames use `E` and `G`, which are e1 and g12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orthotropic: Option<Orthotropic>,
}

/// A material as a file gives it: `E`, `G` and `nu` may be left out of an orthotropic material, whose e1,
/// g12 and u12 they then are.
#[derive(Deserialize)]
struct MaterialFile {
    id: Id,
    #[serde(rename = "E", default)]
    e: Option<f64>,
    #[serde(rename = "G", default)]
    g: Option<f64>,
    #[serde(default)]
    nu: Option<f64>,
    #[serde(default)]
    weight: f64,
    #[serde(rename = "type", default)]
    kind: Option<MaterialType>,
    #[serde(default)]
    fy: Option<f64>,
    #[serde(default)]
    fu: Option<f64>,
    #[serde(default)]
    fc: Option<f64>,
    #[serde(default)]
    fr: Option<f64>,
    #[serde(default)]
    orthotropic: Option<Orthotropic>,
}

impl TryFrom<MaterialFile> for Material {
    type Error = String;

    fn try_from(f: MaterialFile) -> Result<Material, String> {
        let o = f.orthotropic;
        let (e1, g12, u12) = (o.map(|o| o.e[0]), o.map(|o| o.g[0]), o.map(|o| o.nu[0]));
        let Some(e) = f.e.or(e1) else {
            return Err(format!("material {}: give E", f.id));
        };
        Ok(Material {
            id: f.id,
            e,
            g: f.g.or(g12),
            nu: f.nu.or(u12),
            weight: f.weight,
            kind: f.kind,
            fy: f.fy,
            fu: f.fu,
            fc: f.fc,
            fr: f.fr,
            orthotropic: o,
        })
    }
}

/// Orthotropic moduli in the material axes 1, 2, 3: `E` = [e1, e2, e3], `nu` = [u12, u13, u23], `G` =
/// [g12, g13, g23]. Strains from stresses: e11 = s11/e1 - u12 s22/e2 - u13 s33/e3,
/// e22 = -u12 s11/e2 + s22/e2 - u23 s33/e3, e33 = -u13 s11/e3 - u23 s22/e3 + s33/e3 (the matrix
/// symmetric), and each shear strain its stress over its g.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Orthotropic {
    #[serde(rename = "E")]
    pub e: [f64; 3],
    pub nu: [f64; 3],
    #[serde(rename = "G")]
    pub g: [f64; 3],
}

/// Material type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MaterialType {
    Steel,
    Concrete,
    Other,
}

impl Material {
    pub fn shear_modulus(&self) -> f64 {
        match (self.g, self.nu) {
            (Some(g), _) => g,
            (None, Some(nu)) => self.e / (2.0 * (1.0 + nu)),
            (None, None) => 0.0,
        }
    }

    /// Poisson's ratio: `nu`, or from G = E / 2(1 + nu) when only G is given.
    pub fn poisson(&self) -> f64 {
        match (self.nu, self.g) {
            (Some(nu), _) => nu,
            (None, Some(g)) => self.e / (2.0 * g) - 1.0,
            (None, None) => 0.0,
        }
    }
}
