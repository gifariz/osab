//! Shared cracking settings and the fallback for cases whose settings cannot be read.

use osab_solver::cracked::{Bars, Cracking, InnerLayer};
use osab_solver::{Id, Model};
use serde_json::json;

use crate::Report;

pub(crate) struct SlabPreferences {
    pub cover_top: Option<f64>,
    pub cover_bottom: Option<f64>,
    pub diameter: Option<f64>,
    pub inner: InnerLayer,
}

pub(crate) struct Reinforcement {
    pub min_tension_ratio: f64,
    pub top: Option<Bars>,
    pub bottom: Option<Bars>,
}

impl SlabPreferences {
    pub fn missing(&self) -> impl Iterator<Item = &'static str> {
        [
            ("the top cover", self.cover_top),
            ("the bottom cover", self.cover_bottom),
            ("the bar size", self.diameter),
        ]
        .into_iter()
        .filter_map(|(what, value)| value.is_none().then_some(what))
    }

    pub fn build(
        self,
        report: &mut Report,
        crack_beams: bool,
        reinforcement: Option<Reinforcement>,
    ) -> Option<Cracking> {
        let mut settings = json!({
            "cover_top": self.cover_top,
            "cover_bottom": self.cover_bottom,
            "bar_diameter": self.diameter,
        });
        if let Some(bars) = &reinforcement {
            settings["min_tension_ratio"] = json!(bars.min_tension_ratio);
        }
        let Ok(mut cracking) = serde_json::from_value::<Cracking>(settings) else {
            report
                .internal
                .push("the cracking settings could not be made".into());
            return None;
        };
        cracking.inner = self.inner;
        cracking.crack_beams = crack_beams;
        if let Some(bars) = reinforcement {
            cracking.top = bars.top;
            cracking.bottom = bars.bottom;
        }
        Some(cracking)
    }
}

pub(crate) fn linear_cases(
    model: &mut Model,
    report: &mut Report,
    rule: &str,
    what: &str,
) -> Vec<Id> {
    let mut linear = Vec::new();
    for case in &mut model.load_cases {
        if case.cracked.take().is_some() {
            linear.push(case.id.clone());
            report.drop(
                rule,
                what,
                "the case is the linear sum of its loads",
                Some(&case.id.0),
            );
        }
    }
    for case in &mut model.load_cases {
        if let Some(cracked) = (case.stiffness_from).take_if(|from| linear.contains(from)) {
            report.note(on_the_models_stiffness(&case.id, &cracked));
        }
    }
    linear
}

pub(crate) fn on_the_models_stiffness(case: &Id, cracked: &Id) -> String {
    format!("case {case} starts from cracked case {cracked}, which is linear here: it is on the model's stiffness")
}
