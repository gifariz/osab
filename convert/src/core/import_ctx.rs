//! Shared state and helpers for the text importers.

use std::collections::BTreeMap;

use crate::rules::Status;
use crate::text::BadLine;
use crate::units::Units;
use crate::Report;

/// A definition left out, reported with the objects that use it or as ignored when none does.
pub(crate) struct HeldDefinition {
    pub rule: String,
    pub what: String,
    pub effect: String,
    pub used: bool,
    /// The objects left out with it, when counted.
    pub objects: usize,
}

pub(crate) struct Held {
    /// Definitions by kind (material, frame section or area section) and name.
    pub definitions: BTreeMap<(&'static str, String), HeldDefinition>,
    count_objects: bool,
}

impl Held {
    pub fn new(count_objects: bool) -> Self {
        Self {
            definitions: BTreeMap::new(),
            count_objects,
        }
    }

    pub fn hold(
        &mut self,
        kind: &'static str,
        name: &str,
        rule: &str,
        what: String,
        effect: String,
    ) {
        self.definitions
            .entry((kind, name.to_string()))
            .or_insert(HeldDefinition {
                rule: rule.to_string(),
                what,
                effect,
                used: false,
                objects: 0,
            });
    }

    pub fn is_held(&self, kind: &'static str, name: &str) -> bool {
        self.definitions.contains_key(&(kind, name.to_string()))
    }

    /// When an object uses a held definition, report the drop and return `true`.
    pub fn uses_held(
        &mut self,
        kind: &'static str,
        name: &str,
        object: &str,
        report: &mut Report,
    ) -> bool {
        let Some(held) = self.definitions.get_mut(&(kind, name.to_string())) else {
            return false;
        };
        held.used = true;
        if self.count_objects {
            held.objects += 1;
        }
        report.drop(&held.rule, &held.what, &held.effect, Some(object));
        true
    }
}

/// A record read by a handler. The format supplies its rules, reader and handler.
pub(crate) trait RuleRecord<'a, C>: Sized {
    type Entry: 'a;
    type GroupRule: Copy;

    const GROUP_KIND: &'static str;
    const ENTRY_PLURAL: &'static str;

    fn report(ctx: &mut C) -> &mut Report;
    fn read(
        report: &mut Report,
        group: &'a str,
        rule: Self::GroupRule,
        entry: &'a Self::Entry,
    ) -> Option<Self>;
    fn handle(&mut self, ctx: &mut C);
    fn finish(self, report: &mut Report);
    fn take_number(&mut self, field: &str, units: &Units, report: &mut Report) -> Option<f64>;

    fn after_drop(_ctx: &mut C, _id: &str, _entries: &[Self::Entry]) {}
}

pub(crate) struct RuleGroup<'a, Entry, Rule> {
    pub name: &'a str,
    pub line: usize,
    pub entries: &'a [Entry],
    /// Free text counts toward ignored groups only.
    pub free_text_count: usize,
    pub rule: Option<(&'static str, Status, Rule)>,
}

/// Visit groups in the supplied order. `prepare` runs any setup due before each group's records.
pub(crate) fn drive<'a, R: RuleRecord<'a, C>, C, G>(
    ctx: &mut C,
    order: impl IntoIterator<Item = G>,
    mut prepare: impl FnMut(&mut C, G) -> RuleGroup<'a, R::Entry, R::GroupRule>,
) {
    for group in order {
        let group = prepare(ctx, group);
        let Some((id, status, rule)) = group.rule else {
            let effect = format!("its {} {} left out", group.entries.len(), R::ENTRY_PLURAL);
            R::report(ctx).unknown(group.line, R::GROUP_KIND, group.name, "", "", "", &effect);
            continue;
        };
        match status {
            Status::Ignore(reason) => {
                let count = (group.entries.len() + group.free_text_count).max(1);
                R::report(ctx).ignore(id, reason, count);
            }
            Status::Drop(_) | Status::Later(_) => {
                let effect = status.effect().unwrap_or_default();
                for _ in 0..group.entries.len().max(1) {
                    R::report(ctx).drop(id, group.name, &effect, None);
                }
                R::after_drop(ctx, id, group.entries);
            }
            Status::Map => {
                for entry in group.entries {
                    if let Some(mut record) = R::read(R::report(ctx), group.name, rule, entry) {
                        record.handle(ctx);
                        record.finish(R::report(ctx));
                    }
                }
            }
        }
    }
}

pub(crate) fn report_bad_lines(report: &mut Report, lines: &[BadLine]) {
    for line in lines {
        report.unknown(
            line.line,
            "line",
            &line.text,
            "",
            "",
            "",
            &format!("{}: left out", line.message),
        );
    }
}

/// Reads factors in field order, using 1 where a number is missing and `None` when none is read.
pub(crate) fn factors<'a, const N: usize, C>(
    reader: &mut impl RuleRecord<'a, C>,
    units: &Units,
    report: &mut Report,
    fields: &[&str; N],
) -> Option<[f64; N]> {
    factors_from(reader, units, report, fields, [1.0; N])
}

/// Updates the factors named in a record, returning `None` when no factor was read.
pub(crate) fn factors_from<'a, const N: usize, C>(
    reader: &mut impl RuleRecord<'a, C>,
    units: &Units,
    report: &mut Report,
    fields: &[&str; N],
    mut out: [f64; N],
) -> Option<[f64; N]> {
    let mut any = false;
    for (i, field) in fields.iter().enumerate() {
        if let Some(value) = reader.take_number(field, units, report) {
            out[i] = value;
            any = true;
        }
    }
    any.then_some(out)
}
