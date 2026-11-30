//! Units of a text model and the factors that bring each number into OSAB's kN and m.
//!
//! Every numeric field has a [`Dim`]; its factor is (force factor)^a (length factor)^b. Masses are force
//! s² / length, so the time unit (seconds in every file) needs no factor.

use serde::{Deserialize, Serialize};

/// What a number measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dim {
    /// Ratios, modifiers, counts, Poisson's ratio, scale factors of patterns in cases.
    None,
    /// Degrees.
    Angle,
    Length,
    Area,
    /// Second moments of area and torsion constants (length⁴).
    Inertia,
    Force,
    Moment,
    /// Force per length (frame loads).
    LineForce,
    /// Force per area (stresses, moduli, area loads).
    Pressure,
    /// Force per volume.
    WeightDensity,
    /// Force s² / length.
    Mass,
    /// Mass per volume.
    MassDensity,
    /// Mass moment of inertia (force s² length).
    RotMass,
    /// Force per length (joint springs, translations).
    Spring,
    /// Force length per radian (joint springs, rotations).
    RotSpring,
    /// Force per length² (line springs).
    LineSpring,
    /// Force per length³ (area springs, subgrade modulus).
    AreaSpring,
    /// Length per s².
    Accel,
}

impl Dim {
    /// The exponents of force and length.
    pub fn exponents(self) -> (i32, i32) {
        match self {
            Dim::None | Dim::Angle => (0, 0),
            Dim::Length | Dim::Accel => (0, 1),
            Dim::Area => (0, 2),
            Dim::Inertia => (0, 4),
            Dim::Force => (1, 0),
            Dim::Moment | Dim::RotMass | Dim::RotSpring => (1, 1),
            Dim::LineForce | Dim::Mass | Dim::Spring => (1, -1),
            Dim::Pressure | Dim::LineSpring => (1, -2),
            Dim::WeightDensity | Dim::AreaSpring => (1, -3),
            Dim::MassDensity => (1, -4),
        }
    }
}

/// The file's units.
#[derive(Debug, Clone, PartialEq)]
pub struct Units {
    /// kN per force unit.
    pub force: f64,
    /// m per length unit.
    pub length: f64,
    /// The names as the file wrote them: force, length, temperature.
    pub names: [String; 3],
}

impl Units {
    /// kN, m, C: what OSAB models use and the exporter writes.
    pub fn kn_m() -> Units {
        Units {
            force: 1.0,
            length: 1.0,
            names: ["KN".into(), "M".into(), "C".into()],
        }
    }

    /// From names (any case): force `N`, `KN`, `KGF`, `TONF`, `LB`, `KIP`; length `MM`, `CM`, `M`, `IN`,
    /// `FT`; temperature `C` or `F`.
    pub fn from_names(force: &str, length: &str, temperature: &str) -> Result<Units, String> {
        let f = force_factor(force).ok_or_else(|| format!("unknown force unit \"{force}\""))?;
        let l = length_factor(length).ok_or_else(|| format!("unknown length unit \"{length}\""))?;
        if !matches!(temperature.to_ascii_uppercase().as_str(), "C" | "F") {
            return Err(format!("unknown temperature unit \"{temperature}\""));
        }
        Ok(Units {
            force: f,
            length: l,
            names: [force.into(), length.into(), temperature.into()],
        })
    }

    /// From a SAFE `CurrUnits` value such as `lb, in, F`.
    pub fn from_list(list: &str) -> Result<Units, String> {
        let parts: Vec<&str> = list.split(',').map(str::trim).collect();
        match parts.as_slice() {
            [f, l, t] => Units::from_names(f, l, t),
            _ => Err(format!(
                "units \"{list}\" are not force, length, temperature"
            )),
        }
    }

    /// The factor from the file's units to kN and m for numbers of this dimension.
    pub fn factor(&self, dim: Dim) -> f64 {
        let (a, b) = dim.exponents();
        self.force.powi(a) * self.length.powi(b)
    }

    /// A number in the file's units, in kN and m.
    pub fn to_osab(&self, value: f64, dim: Dim) -> f64 {
        value * self.factor(dim)
    }
}

fn force_factor(name: &str) -> Option<f64> {
    Some(match name.to_ascii_uppercase().as_str() {
        "N" => 1e-3,
        "KN" => 1.0,
        "KGF" => 9.80665e-3,
        // Metric tonne-force.
        "TONF" => 9.80665,
        "LB" => 4.4482216152605e-3,
        "KIP" => 4.4482216152605,
        _ => return None,
    })
}

fn length_factor(name: &str) -> Option<f64> {
    Some(match name.to_ascii_uppercase().as_str() {
        "MM" => 1e-3,
        "CM" => 1e-2,
        "M" => 1.0,
        "IN" => 0.0254,
        "FT" => 0.3048,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factors() {
        let u = Units::from_names("N", "MM", "C").unwrap();
        assert!((u.factor(Dim::Pressure) - 1000.0).abs() < 1e-9); // 1 N/mm2 = 1000 kN/m2
        assert!((u.factor(Dim::WeightDensity) - 1e6).abs() < 1e-3); // 1 N/mm3 = 1e6 kN/m3
        assert!((u.factor(Dim::Inertia) - 1e-12).abs() < 1e-24);
        let k = Units::from_list("kip, in, F").unwrap();
        assert!((k.to_osab(1.0, Dim::Pressure) - 6894.757293168361).abs() < 1e-6); // 1 ksi in kPa
        assert!((k.to_osab(1.0, Dim::Mass) - 175.1268352).abs() < 1e-6); // 1 kip s2/in in t
        assert!(Units::from_names("N", "FURLONG", "C").is_err());
        assert!(Units::from_names("N", "M", "K").is_err());
        assert!(Units::from_list("kN, m").is_err());
    }
}
