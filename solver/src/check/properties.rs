use crate::model::{
    AreaModifiers, Deck, DeckType, Fix, FrameModifiers, Model, Nonprismatic, Orthotropic,
    OutputStations, Release, Releases, ShellType, Support, DOF_NAMES,
};
use crate::Error;

impl Orthotropic {
    /// What is wrong with the moduli, if anything: the moduli must be > 0 and the extensional part of the
    /// compliance positive definite.
    pub fn problem(&self) -> Option<&'static str> {
        if !self
            .e
            .iter()
            .chain(&self.g)
            .all(|v| v.is_finite() && *v > 0.0)
        {
            return Some("orthotropic moduli E and G must be > 0");
        }
        if !self.nu.iter().all(|v| v.is_finite()) {
            return Some("orthotropic Poisson's ratios must be numbers");
        }
        // The compliance scaled to unit diagonal: [1, -a, -b; -a, 1, -c; -b, -c, 1].
        let [e1, e2, e3] = self.e;
        let [u12, u13, u23] = self.nu;
        let (a, b, c) = (
            u12 * (e1 / e2).sqrt(),
            u13 * (e1 / e3).sqrt(),
            u23 * (e2 / e3).sqrt(),
        );
        if !(a * a < 1.0 && 1.0 - a * a - b * b - c * c - 2.0 * a * b * c > 0.0) {
            return Some(
                "its Poisson's ratios make the material unstable (the compliance must be positive definite): nu[0] is u12, \
                 the strain along 1 from a stress along 2 (a data sheet's ratio for a stress along 1 is u12 e1 / e2), \
                 and u12 squared must be below e2 / e1",
            );
        }
        None
    }
}

impl Deck {
    /// What is wrong with the deck data, if anything. A deck is always a one-way Membrane.
    pub(crate) fn problem(&self, kind: ShellType, one_way: bool) -> Option<String> {
        if kind != ShellType::Membrane || !one_way {
            return Some("a deck is always a Membrane with one-way load distribution".to_string());
        }
        let lengths = [
            self.slab_depth,
            self.rib_depth,
            self.rib_width_top,
            self.rib_width_bottom,
            self.rib_spacing,
            self.shear_thickness,
            self.unit_weight,
        ];
        if lengths.iter().any(|v| !(v.is_finite() && *v >= 0.0)) {
            return Some("deck dimensions and unit weight must be 0 or more".to_string());
        }
        match self.kind {
            DeckType::Filled if !(self.slab_depth > 0.0 && self.rib_spacing > 0.0) => {
                Some("a filled deck needs a slab depth and a rib spacing > 0".to_string())
            }
            DeckType::Solid if self.slab_depth <= 0.0 => {
                Some("a solid slab deck needs a slab depth > 0".to_string())
            }
            DeckType::Unfilled if self.shear_thickness <= 0.0 => {
                Some("an unfilled deck needs a shear thickness > 0".to_string())
            }
            _ => None,
        }
    }
}

impl FrameModifiers {
    /// The first problem with the values, if any: stiffness factors must be > 0, mass and weight >= 0.
    pub(crate) fn problem(&self) -> Option<String> {
        modifier_problem(&Self::NAMES, &self.as_array(), 6)
    }
}

impl AreaModifiers {
    /// The first problem with the values, if any: stiffness factors must be > 0, mass and weight >= 0.
    pub(crate) fn problem(&self) -> Option<String> {
        modifier_problem(&Self::NAMES, &self.as_array(), 8)
    }
}

/// Checks modifier values: the first `stiffness` must be > 0, the rest (mass, weight) >= 0.
fn modifier_problem(names: &[&str], values: &[f64], stiffness: usize) -> Option<String> {
    values
        .iter()
        .zip(names)
        .enumerate()
        .find_map(|(k, (v, n))| {
            let ok = v.is_finite() && if k < stiffness { *v > 0.0 } else { *v >= 0.0 };
            (!ok).then(|| {
                format!(
                    "property modifier {n} must be a number {} 0",
                    if k < stiffness { ">" } else { ">=" }
                )
            })
        })
}

impl OutputStations {
    pub(crate) fn problem(self) -> Option<&'static str> {
        match self {
            OutputStations::MaxSpacing(s) if !(s.is_finite() && s > 0.0) => {
                Some("the largest spacing must be a number > 0")
            }
            OutputStations::MinNumber(0) => Some("the least number must be 1 or more"),
            _ => None,
        }
    }
}

impl Releases {
    /// Why these releases are refused (they make the frame a mechanism), if they are: an end force
    /// released at both ends (P, V2, V3, T), or a moment released at both ends with the shear that
    /// balances it released at either end.
    pub fn instability(&self) -> Option<String> {
        let m = self.mask();
        let both = |r: Release| m[r.dof()] && m[6 + r.dof()];
        let either = |r: Release| m[r.dof()] || m[6 + r.dof()];
        for r in [Release::P, Release::V2, Release::V3, Release::T] {
            if both(r) {
                return Some(format!("{r:?} is released at both ends"));
            }
        }
        for (mom, shear) in [(Release::M3, Release::V2), (Release::M2, Release::V3)] {
            if both(mom) && either(shear) {
                return Some(format!(
                    "{mom:?} is released at both ends and {shear:?} at an end"
                ));
            }
        }
        None
    }
}

impl Support {
    pub fn restraints(&self) -> Result<[bool; 6], Error> {
        let mut r = [false; 6];
        match &self.fix {
            Fix::Preset(p) => match p.as_str() {
                "fixed" => r = [true; 6],
                "pinned" => r = [true, true, true, false, false, false],
                other => {
                    return Err(Error::Invalid(format!(
                        "support at node {}: unknown preset \"{other}\" (use \"fixed\", \"pinned\" or a list like [\"ux\",\"uz\"])",
                        self.node
                    )))
                }
            },
            Fix::List(list) => {
                for name in list {
                    let i = DOF_NAMES.iter().position(|d| d == name).ok_or_else(|| {
                        Error::Invalid(format!("support at node {}: unknown DOF \"{name}\"", self.node))
                    })?;
                    r[i] = true;
                }
            }
        }
        Ok(r)
    }
}

impl Model {
    /// Why a nonprismatic section's segments cannot be used, if they cannot.
    pub(crate) fn nonprismatic_problem(&self, np: &Nonprismatic) -> Option<String> {
        if np.segments.is_empty() {
            return Some("a nonprismatic section needs at least one segment".into());
        }
        for (k, g) in np.segments.iter().enumerate() {
            for id in [&g.start, &g.end] {
                match self.section(id) {
                    None => return Some(format!("segment {}: unknown section {id}", k + 1)),
                    Some(s) if s.nonprismatic.is_some() => {
                        return Some(format!(
                            "segment {}: section {id} is nonprismatic itself (give ordinary sections)",
                            k + 1
                        ))
                    }
                    Some(s) if s.I23 != 0.0 => {
                        return Some(format!(
                            "segment {}: section {id} has a product of inertia (I23), not allowed in a nonprismatic section",
                            k + 1
                        ))
                    }
                    _ => {}
                }
            }
            let bad = |v: Option<f64>| v.is_some_and(|v| !(v.is_finite() && v >= 0.0));
            if bad(g.length) || bad(g.var_length) || (g.length.is_some() && g.var_length.is_some())
            {
                return Some(format!(
                    "segment {}: give length (absolute) or var_length (a share), a number >= 0",
                    k + 1
                ));
            }
        }
        // All lengths 0 would leave the segments no extent along the frame.
        let total: f64 = np
            .segments
            .iter()
            .map(|g| g.length.or(g.var_length).unwrap_or(1.0))
            .sum();
        if !(total > 0.0) {
            return Some(
                "the segments' lengths are all 0 (give at least one a length or var_length greater than 0)"
                    .into(),
            );
        }
        None
    }
}
