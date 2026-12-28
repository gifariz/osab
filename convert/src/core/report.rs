//! The import and export report: what was converted, what was not and why. Nothing a conversion leaves out
//! goes unreported.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// At most this many object names are kept per report line; the count is always complete.
pub const OBJECTS_SHOWN: usize = 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// `etabs-text` or `safe-text`.
    pub format: String,
    pub program: String,
    pub version: String,
    /// Force, length and temperature units as the file names them.
    pub units: Vec<String>,
    /// The file's first line (where and when it was saved).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<String>,
    pub encoding: String,
}

/// Something the rules do not know: left out, with the first line it was met on and how often.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unknown {
    pub line: usize,
    /// `section`, `keyword`, `key`, `value`, `table`, `field` or `line` (a line that could not be read).
    pub what: String,
    /// Section or table.
    pub section: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keyword: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// What the import did instead ("its records left out", "default used", ...).
    pub effect: String,
    pub count: usize,
}

/// A known item OSAB cannot hold (yet): a **drop** rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotConverted {
    pub rule: String,
    pub what: String,
    pub effect: String,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combos: Vec<String>,
}

/// A dropped or defaulted item on a nonlinear model that changes a strength, a stiffness,
/// a hysteresis, a limit or the damping. Shown first in the report; the underlying row also stays
/// in `not_converted` or `ignored`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    pub rule: String,
    pub what: String,
    pub effect: String,
    pub count: usize,
}

/// A known item with no effect on OSAB's results: an **ignore** rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ignored {
    pub rule: String,
    pub reason: String,
    pub count: usize,
}

/// An OSAB object and the name the text file gave it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Name {
    /// `joint`, `frame`, `link`, `area`.
    pub kind: String,
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<String>,
}

/// A self-check: a number worked out from the source and the same from the OSAB model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub source: f64,
    pub osab: f64,
    /// `ok`, `differs` or `not available`.
    pub verdict: String,
}

/// Export: something the OSAB model has that the written file does not hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotWritten {
    pub what: String,
    pub reason: String,
    pub count: usize,
    /// `what` in words, where it names fields of the model file ([`in_words`]); empty when `what` is words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
}

/// A not-written line's `what` in words: the model file's field paths ("load_patterns[].wind.area_cp") as the
/// part and the field ("load patterns: wind pressure coefficients").
pub fn in_words(what: &str) -> String {
    const PARTS: [(&str, &str); 21] = [
        ("load_patterns[].", "load patterns: "),
        ("load_cases[].", "load cases: "),
        ("load_combinations[].", "load combinations: "),
        ("area_sections[].", "area sections: "),
        ("line_spring_props[].", "line spring properties: "),
        ("link_properties[].", "link properties: "),
        ("hinge_properties[].", "hinge properties: "),
        ("time_functions[].", "time functions: "),
        ("sections[].", "frame sections: "),
        ("materials[].", "materials: "),
        ("groups[].", "groups: "),
        ("masses[].", "joint masses: "),
        ("frames[].", "frames: "),
        ("areas[].", "areas: "),
        ("nodes[].", "joints: "),
        ("links[].", "links: "),
        ("supports[].", "supports: "),
        ("cracking.", "cracking settings: "),
        ("modal.", "modal case: "),
        ("mesh.", "mesh: "),
        ("controls.", "controls: "),
    ];
    const FIELDS: [(&str, &str); 24] = [
        ("wind.area_cp", "wind pressure coefficients"),
        ("deck.unit_weight", "deck unit weight"),
        ("seismic ecc_overrides", "seismic eccentricity overrides"),
        ("shear_centre_offset", "shear centre offset"),
        ("centroid_offset", "centroid offset"),
        ("edge_restraints", "edge restraints"),
        ("self_weight", "own weight"),
        ("wind_loads", "user wind loads"),
        ("line_spring", "line springs"),
        ("crack_beams", "cracked beams"),
        ("beam_bars", "beam bars"),
        ("top/bottom", "top and bottom bars"),
        ("reversible", "reversible loads"),
        ("rebar_E", "bar modulus"),
        ("designed", "slab design"),
        ("cracked", "cracked option"),
        ("starts", "starting cases"),
        ("refine", "refinement"),
        ("u1, u3", "u1 and u3 stiffness"),
        ("auto", "automatic loads"),
        ("color", "colours"),
        ("I23", "product of inertia I23"),
        ("fr", "modulus of rupture"),
        ("uy", "mass along Y"),
    ];
    let Some((from, to)) = PARTS.iter().find(|(p, _)| what.starts_with(p)) else {
        return String::new();
    };
    let rest = &what[from.len()..];
    let (field, tail) = match rest.find(" (") {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let field = FIELDS
        .iter()
        .find(|(f, _)| *f == field)
        .map_or_else(|| field.replace(['_', '.'], " "), |(_, w)| (*w).to_string());
    format!("{to}{field}{tail}")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Warnings promoted to the top on nonlinear models (empty and omitted on linear models).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    pub source: Source,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown: Vec<Unknown>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_converted: Vec<NotConverted>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<Ignored>,
    /// Objects and definitions converted, by kind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub converted: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<Name>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_written: Vec<NotWritten>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Export: the objects written with another label than their own (one note counts them; the list is here,
    /// in the saved report).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relabelled: Vec<String>,
    /// Bugs: a rule says `map` but no handler took the key. Never expected; tests fail on any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub internal: Vec<String>,
    /// Every use of a drop rule on an object, (rule, object), whatever `objects` shows: what the import
    /// takes back when the extra file stands for it ([`Report::undrop`]). Not written.
    #[serde(skip)]
    pub(crate) dropped: Vec<(String, String)>,
    /// Explicit warnings always placed at the top of `warnings` (e.g. approximate conversions).
    #[serde(skip)]
    explicit_warnings: Vec<Warning>,
}

impl Report {
    /// Records an unknown, merged with the same one met before.
    #[allow(clippy::too_many_arguments)]
    pub fn unknown(
        &mut self,
        line: usize,
        what: &str,
        section: &str,
        keyword: &str,
        key: &str,
        value: &str,
        effect: &str,
    ) {
        // An unknown option value is listed per value; unknown keys, keywords and the like once each, the
        // first value as an example.
        let by_value = what == "value" && !key.is_empty();
        if let Some(u) = self.unknown.iter_mut().find(|u| {
            u.what == what
                && u.section == section
                && u.keyword == keyword
                && u.key == key
                && (u.value == value || !by_value)
        }) {
            u.count += 1;
            return;
        }
        self.unknown.push(Unknown {
            line,
            what: what.into(),
            section: section.into(),
            keyword: keyword.into(),
            key: key.into(),
            value: value.into(),
            effect: effect.into(),
            count: 1,
        });
    }

    /// Records `n` uses of an ignore rule.
    pub fn ignore(&mut self, rule: &str, reason: &str, n: usize) {
        if let Some(i) = self.ignored.iter_mut().find(|i| i.rule == rule) {
            i.count += n;
            return;
        }
        self.ignored.push(Ignored {
            rule: rule.into(),
            reason: reason.into(),
            count: n,
        });
    }

    /// Records one use of a drop rule, on an object when there is one.
    pub fn drop(&mut self, rule: &str, what: &str, effect: &str, object: Option<&str>) {
        let entry = match self.not_converted.iter().position(|d| d.rule == rule) {
            Some(i) => &mut self.not_converted[i],
            None => {
                self.not_converted.push(NotConverted {
                    rule: rule.into(),
                    what: what.into(),
                    effect: effect.into(),
                    count: 0,
                    objects: Vec::new(),
                    cases: Vec::new(),
                    combos: Vec::new(),
                });
                self.not_converted.last_mut().unwrap()
            }
        };
        entry.count += 1;
        if let Some(o) = object {
            if entry.objects.len() < OBJECTS_SHOWN && !entry.objects.iter().any(|x| x == o) {
                entry.objects.push(o.to_string());
            }
            self.dropped.push((rule.to_string(), o.to_string()));
        }
    }

    /// The drop rules used on `object` whose rule `keep` accepts, each once.
    pub(crate) fn drops_on(&self, object: &str, keep: impl Fn(&str) -> bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (r, o) in &self.dropped {
            if o == object && keep(r) && !out.contains(r) {
                out.push(r.clone());
            }
        }
        out
    }

    /// Takes back every use of drop rule `rule` on `object` (something else now stands for it).
    pub(crate) fn undrop(&mut self, rule: &str, object: &str) {
        let n = self
            .dropped
            .iter()
            .filter(|(r, o)| r == rule && o == object)
            .count();
        self.dropped.retain(|(r, o)| !(r == rule && o == object));
        if let Some(i) = self.not_converted.iter().position(|d| d.rule == rule) {
            let d = &mut self.not_converted[i];
            d.count = d.count.saturating_sub(n);
            d.objects.retain(|o| o != object);
            if d.count == 0 {
                self.not_converted.remove(i);
            }
        }
    }

    /// Export: records something not written.
    pub fn not_written(&mut self, what: &str, reason: &str, n: usize) {
        if let Some(w) = self.not_written.iter_mut().find(|w| w.what == what) {
            w.count += n;
            return;
        }
        self.not_written.push(NotWritten {
            what: what.into(),
            reason: reason.into(),
            count: n,
            words: in_words(what),
        });
    }

    pub fn count(&mut self, kind: &str, n: usize) {
        *self.converted.entry(kind.to_string()).or_default() += n;
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    /// Records an explicit top-level warning (placed first in `warnings`, even for converted items
    /// that are not in `not_converted`).
    pub fn warn(&mut self, rule: &str, what: &str, effect: &str, count: usize) {
        if let Some(w) = self
            .explicit_warnings
            .iter_mut()
            .find(|w| w.rule == rule && w.what == what)
        {
            w.count += count;
            return;
        }
        self.explicit_warnings.push(Warning {
            rule: rule.into(),
            what: what.into(),
            effect: effect.into(),
            count,
        });
    }

    /// Promotes warning-flagged rules from `not_converted` (and `ignored`, e.g. unused nonlinear
    /// material curves) to `warnings` when the imported model is nonlinear. Linear models get no
    /// promoted warnings (explicit warnings are always kept).
    pub fn populate_warnings(&mut self, model: &osab_solver::Model, warns: impl Fn(&str) -> bool) {
        self.warnings = self.explicit_warnings.clone();
        if !is_nonlinear_model(model) {
            return;
        }
        for d in &self.not_converted {
            if warns(&d.rule) {
                self.warnings.push(Warning {
                    rule: d.rule.clone(),
                    what: d.what.clone(),
                    effect: d.effect.clone(),
                    count: d.count,
                });
            }
        }
        for i in &self.ignored {
            if warns(&i.rule) && !self.warnings.iter().any(|w| w.rule == i.rule) {
                let what = if i.rule == "material.nonlinear" {
                    "nonlinear material curve".to_string()
                } else {
                    i.rule.clone()
                };
                self.warnings.push(Warning {
                    rule: i.rule.clone(),
                    what,
                    effect: i.reason.clone(),
                    count: i.count,
                });
            }
        }
    }

    /// The report as text, the most important first: unknowns, not converted, not written, checks that
    /// differ, then counts, notes and ignored items.
    pub fn text(&self) -> String {
        let mut out = String::new();
        let s = &self.source;
        out.push_str(&format!(
            "{} {} ({}), units {}\n",
            s.program,
            s.version,
            s.format,
            s.units.join(" ")
        ));
        for i in &self.internal {
            out.push_str(&format!("INTERNAL ERROR: {i}\n"));
        }
        if !self.warnings.is_empty() {
            out.push_str(&format!("WARNINGS ({}):\n", self.warnings.len()));
            for w in &self.warnings {
                out.push_str(&format!(
                    "  {} [{}]: {} (x{})\n",
                    w.what, w.rule, w.effect, w.count
                ));
            }
        }
        if !self.unknown.is_empty() {
            out.push_str(&format!("UNKNOWN ({}): left out\n", self.unknown.len()));
            for u in &self.unknown {
                let mut what = u.section.clone();
                for part in [&u.keyword, &u.key, &u.value] {
                    if !part.is_empty() {
                        what.push_str(" / ");
                        what.push_str(part);
                    }
                }
                out.push_str(&format!(
                    "  line {}: {} {}: {} (x{})\n",
                    u.line, u.what, what, u.effect, u.count
                ));
            }
        }
        if !self.not_converted.is_empty() {
            out.push_str(&format!("NOT CONVERTED ({}):\n", self.not_converted.len()));
            for d in &self.not_converted {
                out.push_str(&format!(
                    "  {} [{}]: {} (x{})",
                    d.what, d.rule, d.effect, d.count
                ));
                if !d.objects.is_empty() {
                    out.push_str(&format!("; objects {}", d.objects.join(", ")));
                    if d.count > d.objects.len() {
                        out.push_str(", ...");
                    }
                }
                if !d.cases.is_empty() {
                    out.push_str(&format!("; cases {}", d.cases.join(", ")));
                }
                if !d.combos.is_empty() {
                    out.push_str(&format!("; combinations {}", d.combos.join(", ")));
                }
                out.push('\n');
            }
        }
        if !self.not_written.is_empty() {
            out.push_str(&format!("NOT WRITTEN ({}):\n", self.not_written.len()));
            for w in &self.not_written {
                let what = if w.words.is_empty() {
                    &w.what
                } else {
                    &w.words
                };
                out.push_str(&format!("  {what}: {} (x{})\n", w.reason, w.count));
            }
        }
        for c in self.checks.iter().filter(|c| c.verdict != "ok") {
            out.push_str(&format!(
                "CHECK {}: {} source {} OSAB {}\n",
                c.verdict, c.name, c.source, c.osab
            ));
        }
        if !self.converted.is_empty() {
            let counts: Vec<String> = self
                .converted
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect();
            out.push_str(&format!("Converted: {}\n", counts.join(", ")));
        }
        for n in &self.notes {
            out.push_str(&format!("Note: {n}\n"));
        }
        if !self.ignored.is_empty() {
            out.push_str(&format!("Ignored ({}):\n", self.ignored.len()));
            for i in &self.ignored {
                out.push_str(&format!("  {} [{}] (x{})\n", i.reason, i.rule, i.count));
            }
        }
        out
    }
}

/// Whether the imported model carries any nonlinear component or nonlinear case.
pub fn is_nonlinear_model(m: &osab_solver::Model) -> bool {
    !m.hinge_properties.is_empty()
        || !m.hinge_rules.is_empty()
        || m.frames.iter().any(|f| !f.hinges.is_empty())
        || m.link_properties.iter().any(|p| !p.nonlinear.is_empty())
        || m.area_sections
            .iter()
            .any(|s| s.wall_reinforcement.is_some())
        || m.areas.iter().any(|a| a.wall_reinforcement.is_some())
        || m.materials.iter().any(|mat| mat.nonlinear.is_some())
        || m.load_cases.iter().any(|c| c.nonlinear.is_some())
        || m.history_cases.iter().any(|c| c.nonlinear.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_keys_merge_and_option_values_do_not() {
        let mut r = Report::default();
        r.unknown(3, "key", "S", "K", "NEW", "1", "left out");
        r.unknown(4, "key", "S", "K", "NEW", "2", "left out");
        r.unknown(5, "value", "S", "K", "TYPE", "A", "default used");
        r.unknown(6, "value", "S", "K", "TYPE", "B", "default used");
        r.unknown(7, "value", "S", "K", "TYPE", "A", "default used");
        let got: Vec<(usize, &str, usize)> = r
            .unknown
            .iter()
            .map(|u| (u.line, u.value.as_str(), u.count))
            .collect();
        assert_eq!(got, [(3, "1", 2), (5, "A", 2), (6, "B", 1)]);
    }
}
