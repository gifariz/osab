use std::collections::BTreeMap;

use osab_solver::model::{OneSided, Spring, ONE_SIDED_JOINT};

/// A quick point spring has one option for its translational stiffnesses.
pub(crate) fn point_sides(k: [f64; 6], side: Option<OneSided>) -> BTreeMap<String, OneSided> {
    ONE_SIDED_JOINT
        .into_iter()
        .zip(k)
        .filter_map(|(direction, stiffness)| {
            side.filter(|_| stiffness > 0.0)
                .map(|side| (direction.to_string(), side))
        })
        .collect()
}

/// Can one option reproduce every active translational direction of a point spring?
pub(crate) fn point_side(spring: &Spring) -> Result<Option<OneSided>, ()> {
    let side = spring.one_sided.values().next().copied();
    if point_sides(spring.as_array(), side) == spring.one_sided {
        Ok(side)
    } else {
        Err(())
    }
}

pub(crate) fn spaced_side(value: &str) -> Option<OneSided> {
    if value.eq_ignore_ascii_case("Compression Only") {
        Some(OneSided::Compression)
    } else if value.eq_ignore_ascii_case("Tension Only") {
        Some(OneSided::Tension)
    } else {
        None
    }
}

pub(crate) fn spaced_option(side: OneSided) -> &'static str {
    match side {
        OneSided::Compression => "Compression Only",
        OneSided::Tension => "Tension Only",
    }
}
