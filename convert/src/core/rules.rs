//! Rules as data, and the readers that make every token count.
//!
//! Each format lists its sections (tables), keywords and keys (fields) with a status: `Map` (a handler
//! converts it), `Ignore` (no effect on any OSAB result; the reason is reported) or `Drop` (affects results,
//! OSAB cannot hold it yet; reported as not converted). Anything not listed is unknown: left out and
//! reported. A handler reads a record through [`Rec`] (a table row through [`RowReader`]), which remembers
//! what it took; [`Rec::finish`] reports every key left over by its rule, and a key whose rule says `Map`
//! but that no handler took as an internal error (a test fails on any).

use crate::report::Report;
use crate::text::keyword::{Record, Token};
use crate::text::table::Row;
use crate::units::{Dim, Units};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Map,
    /// The reason it has no effect on OSAB's results.
    Ignore(&'static str),
    /// The effect of leaving it out.
    Drop(&'static str),
    /// Known and convertible, not converted yet: the converter task that will.
    /// Reported like a drop; the task turns it into `Map` and adds its fixture.
    Later(&'static str),
}

impl Status {
    /// What the report says when the item is left out: a drop's effect or the task a later item waits for;
    /// `None` for `Map` and `Ignore`.
    pub fn effect(&self) -> Option<String> {
        match self {
            Status::Drop(e) => Some(e.to_string()),
            Status::Later(task) => Some(later(task)),
            Status::Map | Status::Ignore(_) => None,
        }
    }
}

/// The report's words for an item a converter task will convert (the task itself stays in the rule tables and
/// `docs/CONVERTER_RULES.md`, not in the report).
pub fn later(_task: &str) -> String {
    "not converted yet: left out".to_string()
}

/// A rule for one value of an option key (`SHAPE "Steel Channel"`, `OBJMESHTYPE "AUTOMESH"`). A key with
/// value rules reports every other value as unknown.
#[derive(Debug, Clone, Copy)]
pub struct ValueRule {
    pub value: &'static str,
    /// The rule id for drop, later and ignore values (`map` values share the key's id: empty here).
    pub id: &'static str,
    pub status: Status,
    /// Promoted to `report.warnings` on nonlinear models.
    pub warn: bool,
}

impl ValueRule {
    pub const fn map(value: &'static str) -> ValueRule {
        ValueRule {
            value,
            id: "",
            status: Status::Map,
            warn: false,
        }
    }
    pub const fn ignore(value: &'static str, id: &'static str, reason: &'static str) -> ValueRule {
        ValueRule {
            value,
            id,
            status: Status::Ignore(reason),
            warn: false,
        }
    }
    pub const fn drop(value: &'static str, id: &'static str, effect: &'static str) -> ValueRule {
        ValueRule {
            value,
            id,
            status: Status::Drop(effect),
            warn: false,
        }
    }
    pub const fn later(value: &'static str, id: &'static str, task: &'static str) -> ValueRule {
        ValueRule {
            value,
            id,
            status: Status::Later(task),
            warn: false,
        }
    }
    pub const fn warn(self) -> ValueRule {
        ValueRule { warn: true, ..self }
    }
}

/// How many tokens follow a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    /// The next token, whatever it is (`TYPE RIGID`, `HEIGHT 3000`, `SECTION "B1"`).
    One,
    /// Every token up to the next bare word (`SET "1" "L5" "D1"`).
    Many,
    /// None.
    Zero,
}

/// The tokens after a keyword that come before its keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Positional {
    /// Up to the first bare word.
    Free,
    /// Exactly this many (bare words included: `LINE "C1" COLUMN "1" "1" 1`).
    Fixed(usize),
    /// An area's connectivity: label, type word, the corner count k, then k points and k story offsets.
    Area,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyRule {
    pub key: &'static str,
    /// Rule id (a fixture folder `tests/fixtures/rules/<id>/` shows it).
    pub id: &'static str,
    pub arity: Arity,
    /// The dimension of its number(s); `None` for text, option values and keys without values.
    pub dim: Option<Dim>,
    pub status: Status,
    /// The values of an option key ([`Rec::choose`]); empty: any value.
    pub values: &'static [ValueRule],
    /// Promoted to `report.warnings` on nonlinear models.
    pub warn: bool,
}

impl KeyRule {
    pub const fn map(
        key: &'static str,
        id: &'static str,
        arity: Arity,
        dim: Option<Dim>,
    ) -> KeyRule {
        KeyRule {
            key,
            id,
            arity,
            dim,
            status: Status::Map,
            values: &[],
            warn: false,
        }
    }
    pub const fn ignore(
        key: &'static str,
        id: &'static str,
        arity: Arity,
        reason: &'static str,
    ) -> KeyRule {
        KeyRule {
            key,
            id,
            arity,
            dim: None,
            status: Status::Ignore(reason),
            values: &[],
            warn: false,
        }
    }
    pub const fn drop(
        key: &'static str,
        id: &'static str,
        arity: Arity,
        effect: &'static str,
    ) -> KeyRule {
        KeyRule {
            key,
            id,
            arity,
            dim: None,
            status: Status::Drop(effect),
            values: &[],
            warn: false,
        }
    }
    pub const fn later(
        key: &'static str,
        id: &'static str,
        arity: Arity,
        task: &'static str,
    ) -> KeyRule {
        KeyRule {
            key,
            id,
            arity,
            dim: None,
            status: Status::Later(task),
            values: &[],
            warn: false,
        }
    }
    /// The same rule with value rules (an option key).
    pub const fn with(self, values: &'static [ValueRule]) -> KeyRule {
        KeyRule { values, ..self }
    }
    pub const fn warn(self) -> KeyRule {
        KeyRule { warn: true, ..self }
    }
    pub fn value(&self, value: &str) -> Option<&'static ValueRule> {
        self.values.iter().find(|v| v.value == value)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct KeywordRule {
    pub section: &'static str,
    pub keyword: &'static str,
    pub id: &'static str,
    pub positional: Positional,
    /// `Map`: a handler reads the record; `Ignore` / `Drop`: the whole record.
    pub status: Status,
    pub keys: &'static [KeyRule],
}

impl KeywordRule {
    pub fn key(&self, key: &str) -> Option<&'static KeyRule> {
        self.keys.iter().find(|k| k.key == key)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SectionRule {
    pub name: &'static str,
    pub id: &'static str,
    /// `Map`: its keywords have rules; `Ignore` / `Drop`: the whole section.
    pub status: Status,
}

/// One key of a record and the tokens after it.
#[derive(Debug)]
struct Pair<'a> {
    /// Empty for tokens standing where a key should be.
    key: &'a str,
    values: Vec<&'a Token>,
    taken: bool,
}

/// A record split into its positional tokens and its keys, read by a handler.
pub struct Rec<'a> {
    pub record: &'a Record,
    pub section: &'a str,
    pub rule: &'static KeywordRule,
    /// The tokens before the keys.
    pub pos: Vec<&'a Token>,
    pairs: Vec<Pair<'a>>,
    /// How many positional tokens the handler used ([`Rec::used`]); the rest are reported.
    pos_used: usize,
    /// The OSAB object the record belongs to, for drop reports (set by the handler).
    pub object: Option<String>,
    /// Preserve the control report for the established cracked-case mapping.
    pub(crate) cracked_controls: bool,
    /// Repeated groups ([`Rec::group_by`]): the group keys and the open group's range of pairs.
    groups: Option<Groups>,
}

/// Repeated groups of keys in one record (`LOADPAT "p" SF s LOADPAT "q" SF t`): a key other than a group key is
/// taken only inside the group the last group key taken opened, so a group that lacks one cannot take the next
/// group's.
struct Groups {
    keys: &'static [&'static str],
    from: usize,
    to: usize,
}

impl<'a> Rec<'a> {
    pub fn new(record: &'a Record, section: &'a str, rule: &'static KeywordRule) -> Rec<'a> {
        let t = &record.tokens;
        let npos = match rule.positional {
            Positional::Free => t.iter().position(Token::is_word).unwrap_or(t.len()),
            Positional::Fixed(n) => n.min(t.len()),
            Positional::Area => {
                let k = t.get(2).and_then(Token::number).unwrap_or(0.0).max(0.0) as usize;
                (3 + 2 * k).min(t.len())
            }
        };
        let pos = t[..npos].iter().collect();
        let mut pairs: Vec<Pair> = Vec::new();
        let mut i = npos;
        while i < t.len() {
            let tok = &t[i];
            if !tok.is_word() {
                // A value where a key should be.
                match pairs.last_mut() {
                    Some(p) if p.key.is_empty() => p.values.push(tok),
                    _ => pairs.push(Pair {
                        key: "",
                        values: vec![tok],
                        taken: false,
                    }),
                }
                i += 1;
                continue;
            }
            let key = tok.as_str();
            i += 1;
            let mut values = Vec::new();
            match rule.key(key).map(|r| r.arity) {
                Some(Arity::Zero) => {}
                Some(Arity::One) => {
                    if i < t.len() {
                        values.push(&t[i]);
                        i += 1;
                    }
                }
                Some(Arity::Many) | None => {
                    while i < t.len() && !t[i].is_word() {
                        values.push(&t[i]);
                        i += 1;
                    }
                }
            }
            pairs.push(Pair {
                key,
                values,
                taken: false,
            });
        }
        Rec {
            record,
            section,
            rule,
            pos,
            pairs,
            pos_used: 0,
            object: None,
            cracked_controls: false,
            groups: None,
        }
    }

    /// Reads the record as repeated groups that each start with one of `keys` (see [`Groups`]); until
    /// [`Rec::end_groups`], taking a group key opens its group. Keys before the first group key belong to none.
    pub fn group_by(&mut self, keys: &'static [&'static str]) {
        let to = self.next_group(keys, 0);
        self.groups = Some(Groups { keys, from: 0, to });
    }

    /// Back to taking keys anywhere in the record.
    pub fn end_groups(&mut self) {
        self.groups = None;
    }

    /// The place of the first group key at or after `from`, else the end.
    fn next_group(&self, keys: &[&str], from: usize) -> usize {
        (from..self.pairs.len())
            .find(|&i| keys.contains(&self.pairs[i].key))
            .unwrap_or(self.pairs.len())
    }

    /// Says that the handler used the first `n` positional tokens; [`Rec::finish`] reports any others.
    pub fn used(&mut self, n: usize) {
        self.pos_used = self.pos_used.max(n);
    }

    /// The text of a positional token.
    pub fn pos_text(&self, i: usize) -> Option<&'a str> {
        self.pos.get(i).map(|t| t.as_str())
    }

    /// A positional number in kN and m.
    pub fn pos_number(&self, i: usize, dim: Dim, units: &Units) -> Option<f64> {
        self.pos
            .get(i)
            .and_then(|t| t.number())
            .map(|v| units.to_osab(v, dim))
    }

    /// Every key of the record with its tokens (taken or not), in order.
    pub fn pairs(&self) -> impl Iterator<Item = (&'a str, &[&'a Token])> + '_ {
        self.pairs.iter().map(|p| (p.key, p.values.as_slice()))
    }

    pub fn has(&self, key: &str) -> bool {
        self.pairs.iter().any(|p| p.key == key && !p.taken)
    }

    /// Reads the first value without marking the key as taken.
    pub(crate) fn peek_text(&self, key: &str) -> Option<&'a str> {
        self.pairs
            .iter()
            .find(|p| p.key == key && !p.taken)?
            .values
            .first()
            .map(|t| t.as_str())
    }

    /// Takes the next occurrence of a key: its tokens (inside the open group when reading groups).
    pub fn take(&mut self, key: &str) -> Option<Vec<&'a Token>> {
        let group_key = self.groups.as_ref().is_some_and(|g| g.keys.contains(&key));
        let (from, to) = match &self.groups {
            Some(g) if !group_key => (g.from, g.to),
            _ => (0, self.pairs.len()),
        };
        let i = (from..to).find(|&i| self.pairs[i].key == key && !self.pairs[i].taken)?;
        self.pairs[i].taken = true;
        if group_key {
            let keys = self.groups.as_ref().map(|g| g.keys).unwrap_or(&[]);
            let to = self.next_group(keys, i + 1);
            if let Some(g) = &mut self.groups {
                g.from = i + 1;
                g.to = to;
            }
        }
        Some(self.pairs[i].values.clone())
    }

    /// Takes a key with one text value.
    pub fn take_text(&mut self, key: &str) -> Option<&'a str> {
        self.take(key).and_then(|v| v.first().map(|t| t.as_str()))
    }

    /// Takes a key with one number, converted by the key's dimension. A value that is not a number is
    /// reported as unknown and gives `None`.
    pub fn take_number(&mut self, key: &str, units: &Units, report: &mut Report) -> Option<f64> {
        let rule = self.rule.key(key);
        let values = self.take(key)?;
        let Some(v) = values.first().and_then(|t| t.number()) else {
            let text = values.first().map(|t| t.as_str()).unwrap_or("");
            report.unknown(
                self.record.line,
                "value",
                self.section,
                &self.record.keyword,
                key,
                text,
                "not a number: left out",
            );
            return None;
        };
        let dim = rule.and_then(|r| r.dim).unwrap_or(Dim::None);
        Some(units.to_osab(v, dim))
    }

    /// Takes a key with one number converted by `dim` instead of the key's own (a key whose dimension
    /// depends on another key, like `FVAL` after `TYPE "POINTF"` or `"UNIFF"`).
    pub fn take_number_as(
        &mut self,
        key: &str,
        dim: Dim,
        units: &Units,
        report: &mut Report,
    ) -> Option<f64> {
        let v = self.take_number(key, &Units::kn_m(), report)?;
        Some(units.to_osab(v, dim))
    }

    /// Takes a `Yes`/`No` key (any case); another value is reported and gives `None`.
    pub fn take_yes(&mut self, key: &str, report: &mut Report) -> Option<bool> {
        let v = self.take_text(key)?;
        match v.to_ascii_lowercase().as_str() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => {
                self.unknown_value(key, v, report);
                None
            }
        }
    }

    /// Takes an option key: its value and the value's rule (`None`: a value the rules do not list, or a
    /// key without value rules). Reports nothing: for definitions, which are reported only when used.
    pub fn option(&mut self, key: &str) -> Option<(&'a str, Option<&'static ValueRule>)> {
        let rule = self.rule.key(key);
        let v = self.take_text(key)?;
        Some((v, rule.and_then(|r| r.value(v))))
    }

    /// Takes an option key and reports what its value rule says: `Some(value)` for a `map` value; an
    /// ignored, dropped or later value is reported (on [`Rec::object`]) and an unlisted one as unknown, and
    /// both give `None` (the handler then uses the default or leaves the object out).
    pub fn choose(&mut self, key: &str, report: &mut Report) -> Option<&'a str> {
        self.choose_inner(key, report, "default used")
    }

    /// Like [`Rec::choose`], for handlers that drop the record or item when `None` is returned: an
    /// unlisted value is reported with effect `"left out"` rather than `"default used"`.
    pub fn choose_or_drop(&mut self, key: &str, report: &mut Report) -> Option<&'a str> {
        self.choose_inner(key, report, "left out")
    }

    fn choose_inner(
        &mut self,
        key: &str,
        report: &mut Report,
        unknown_effect: &str,
    ) -> Option<&'a str> {
        let (v, rule) = self.option(key)?;
        match rule.map(|r| r.status) {
            Some(Status::Map) => Some(v),
            Some(Status::Ignore(reason)) => {
                report.ignore(rule.unwrap().id, reason, 1);
                None
            }
            Some(s) => {
                let what = format!("{key} \"{v}\"");
                let effect = s.effect().unwrap_or_default();
                report.drop(rule.unwrap().id, &what, &effect, self.object.as_deref());
                None
            }
            None => {
                report.unknown(
                    self.record.line,
                    "value",
                    self.section,
                    &self.record.keyword,
                    key,
                    v,
                    unknown_effect,
                );
                None
            }
        }
    }

    /// Takes every key and positional token: for records of something left out as a whole (reported
    /// once by the handler).
    pub fn take_all(&mut self) {
        self.pos_used = self.pos.len();
        for p in &mut self.pairs {
            p.taken = true;
        }
    }

    /// Reports an option value the rules do not know; the handler then uses the key's default.
    pub fn unknown_value(&self, key: &str, value: &str, report: &mut Report) {
        report.unknown(
            self.record.line,
            "value",
            self.section,
            &self.record.keyword,
            key,
            value,
            "default used",
        );
    }

    /// Reports an option value the rules do not know when the handler leaves the record or item out.
    pub fn unknown_value_dropped(&self, key: &str, value: &str, report: &mut Report) {
        report.unknown(
            self.record.line,
            "value",
            self.section,
            &self.record.keyword,
            key,
            value,
            "left out",
        );
    }

    /// Reports every key no handler took: by its rule (ignored, not converted), or as unknown.
    pub fn finish(self, report: &mut Report) {
        if self.pos.len() > self.pos_used {
            let extra: Vec<&str> = self.pos[self.pos_used..]
                .iter()
                .map(|t| t.as_str())
                .collect();
            report.unknown(
                self.record.line,
                "value",
                self.section,
                &self.record.keyword,
                "",
                &extra.join(" "),
                "positional values not read: left out",
            );
        }
        for p in self.pairs.iter().filter(|p| !p.taken) {
            let value: Vec<&str> = p.values.iter().map(|t| t.as_str()).collect();
            let value = value.join(" ");
            if p.key.is_empty() {
                report.unknown(
                    self.record.line,
                    "value",
                    self.section,
                    &self.record.keyword,
                    "",
                    &value,
                    "a value without a key: left out",
                );
                continue;
            }
            match self.rule.key(p.key) {
                Some(r) => match r.status {
                    Status::Ignore(reason) => {
                        let (id, reason) =
                            solution_control_report(r.id, reason, self.cracked_controls);
                        report.ignore(id, reason, 1);
                    }
                    Status::Drop(_) | Status::Later(_) => report.drop(
                        r.id,
                        p.key,
                        &r.status.effect().unwrap_or_default(),
                        self.object.as_deref(),
                    ),
                    Status::Map => report.internal.push(format!(
                        "line {}: {} {} {}: rule {} is map but no handler took it",
                        self.record.line, self.section, self.record.keyword, p.key, r.id
                    )),
                },
                None => report.unknown(
                    self.record.line,
                    "key",
                    self.section,
                    &self.record.keyword,
                    p.key,
                    &value,
                    "left out",
                ),
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FieldRule {
    pub field: &'static str,
    pub id: &'static str,
    pub dim: Option<Dim>,
    pub status: Status,
    /// The values of an option field ([`RowReader::choose`]); empty: any value.
    pub values: &'static [ValueRule],
    /// Promoted to `report.warnings` on nonlinear models.
    pub warn: bool,
}

impl FieldRule {
    pub const fn map(field: &'static str, id: &'static str, dim: Option<Dim>) -> FieldRule {
        FieldRule {
            field,
            id,
            dim,
            status: Status::Map,
            values: &[],
            warn: false,
        }
    }
    pub const fn ignore(field: &'static str, id: &'static str, reason: &'static str) -> FieldRule {
        FieldRule {
            field,
            id,
            dim: None,
            status: Status::Ignore(reason),
            values: &[],
            warn: false,
        }
    }
    pub const fn drop(field: &'static str, id: &'static str, effect: &'static str) -> FieldRule {
        FieldRule {
            field,
            id,
            dim: None,
            status: Status::Drop(effect),
            values: &[],
            warn: false,
        }
    }
    pub const fn later(field: &'static str, id: &'static str, task: &'static str) -> FieldRule {
        FieldRule {
            field,
            id,
            dim: None,
            status: Status::Later(task),
            values: &[],
            warn: false,
        }
    }
    /// The same rule with value rules (an option field).
    pub const fn with(self, values: &'static [ValueRule]) -> FieldRule {
        FieldRule { values, ..self }
    }
    pub const fn warn(self) -> FieldRule {
        FieldRule { warn: true, ..self }
    }
    pub fn value(&self, value: &str) -> Option<&'static ValueRule> {
        self.values.iter().find(|v| v.value == value)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TableRule {
    pub table: &'static str,
    pub id: &'static str,
    /// `Map`: a handler reads its rows; `Ignore` / `Drop`: the whole table.
    pub status: Status,
    pub fields: &'static [FieldRule],
}

/// A table row read by a handler: like [`Rec`], every field it leaves is reported by its rule.
pub struct RowReader<'a> {
    pub row: &'a Row,
    pub table: &'a str,
    pub rule: &'static TableRule,
    /// Field rules every table shares (GUID, colour, notes).
    pub common: &'static [FieldRule],
    taken: Vec<bool>,
    pub object: Option<String>,
    /// Preserve the control report for the established cracked-case mapping.
    pub(crate) cracked_controls: bool,
}

impl<'a> RowReader<'a> {
    pub fn new(
        row: &'a Row,
        table: &'a str,
        rule: &'static TableRule,
        common: &'static [FieldRule],
    ) -> RowReader<'a> {
        RowReader {
            row,
            table,
            rule,
            common,
            taken: vec![false; row.fields.len()],
            object: None,
            cracked_controls: false,
        }
    }

    fn field_rule(&self, name: &str) -> Option<&'static FieldRule> {
        self.rule
            .fields
            .iter()
            .chain(self.common.iter())
            .find(|f| f.field == name)
    }

    /// Takes a field's text.
    pub fn take(&mut self, name: &str) -> Option<&'a str> {
        let i = self
            .row
            .fields
            .iter()
            .enumerate()
            .position(|(i, f)| f.name == name && !self.taken[i])?;
        self.taken[i] = true;
        Some(self.row.fields[i].value.as_str())
    }

    /// Takes a number, converted by the field's dimension; a value that is not a number is reported.
    pub fn take_number(&mut self, name: &str, units: &Units, report: &mut Report) -> Option<f64> {
        match self.try_take_number(name, units)? {
            Ok(value) => Some(value),
            Err(text) => {
                report.unknown(
                    self.row.line,
                    "value",
                    self.table,
                    "",
                    name,
                    text,
                    "not a number: left out",
                );
                None
            }
        }
    }

    /// Takes a number in OSAB units. Returns `None` for an absent field and the original text on error.
    pub(crate) fn try_take_number(
        &mut self,
        name: &str,
        units: &Units,
    ) -> Option<Result<f64, &'a str>> {
        let dim = self
            .field_rule(name)
            .and_then(|r| r.dim)
            .unwrap_or(Dim::None);
        let text = self.take(name)?;
        Some(match text.parse::<f64>() {
            Ok(v) if crate::text::is_number(text) => Ok(units.to_osab(v, dim)),
            _ => Err(text),
        })
    }

    /// Takes a Yes/No field.
    pub fn take_yes(&mut self, name: &str, report: &mut Report) -> Option<bool> {
        match self.take(name)? {
            "Yes" => Some(true),
            "No" => Some(false),
            other => {
                self.unknown_value(name, other, report);
                None
            }
        }
    }

    pub fn unknown_value(&self, name: &str, value: &str, report: &mut Report) {
        report.unknown(
            self.row.line,
            "value",
            self.table,
            "",
            name,
            value,
            "default used",
        );
    }

    /// Whether the row has the field and no handler took it yet.
    pub fn has(&self, name: &str) -> bool {
        self.row
            .fields
            .iter()
            .enumerate()
            .any(|(i, f)| f.name == name && !self.taken[i])
    }

    /// Takes an option field: its value and the value's rule (`None`: a value the rules do not list, or a
    /// field without value rules). Reports nothing: for definitions, reported only when used.
    pub fn option(&mut self, name: &str) -> Option<(&'a str, Option<&'static ValueRule>)> {
        let rule = self.field_rule(name);
        let v = self.take(name)?;
        Some((v, rule.and_then(|r| r.value(v))))
    }

    /// Takes an option field and reports what its value rule says, as [`Rec::choose`]: `Some(value)` for a
    /// `map` value; an ignored, dropped or later value is reported (on [`RowReader::object`]) and an
    /// unlisted one as unknown, and both give `None`.
    pub fn choose(&mut self, name: &str, report: &mut Report) -> Option<&'a str> {
        let (v, rule) = self.option(name)?;
        match rule.map(|r| r.status) {
            Some(Status::Map) => Some(v),
            Some(Status::Ignore(reason)) => {
                report.ignore(rule.unwrap().id, reason, 1);
                None
            }
            Some(s) => {
                let what = format!("{name} \"{v}\"");
                let effect = s.effect().unwrap_or_default();
                report.drop(rule.unwrap().id, &what, &effect, self.object.as_deref());
                None
            }
            None => {
                self.unknown_value(name, v, report);
                None
            }
        }
    }

    /// Takes every field: for rows of something left out as a whole (reported once by the handler).
    pub fn take_all(&mut self) {
        self.taken.iter_mut().for_each(|t| *t = true);
    }

    pub fn finish(self, report: &mut Report) {
        for (i, f) in self.row.fields.iter().enumerate() {
            if self.taken[i] {
                continue;
            }
            match self.field_rule(&f.name) {
                Some(r) => match r.status {
                    Status::Ignore(reason) => {
                        let (id, reason) =
                            solution_control_report(r.id, reason, self.cracked_controls);
                        report.ignore(id, reason, 1);
                    }
                    Status::Drop(_) | Status::Later(_) => report.drop(
                        r.id,
                        &f.name,
                        &r.status.effect().unwrap_or_default(),
                        self.object.as_deref(),
                    ),
                    Status::Map => report.internal.push(format!(
                        "line {}: {} {}: rule {} is map but no handler took it",
                        self.row.line, self.table, f.name, r.id
                    )),
                },
                None => report.unknown(
                    self.row.line,
                    "field",
                    self.table,
                    "",
                    &f.name,
                    &f.value,
                    "left out",
                ),
            }
        }
    }
}

pub const GEOMETRY_LARGE_DISPLACEMENT: (&str, &str) = (
    "case.geometry.large-displacement",
    "large displacements are run as P-Delta",
);
pub const GEOMETRY_UNUSED: (&str, &str) = (
    "case.geometry.unused",
    "geometric nonlinearity is not used for this case type",
);

pub const DEPENDENCY_MISSING: (&str, &str) = (
    "case.dependency.missing",
    "the named nonlinear static case is missing or was left out: the dependent case is left out",
);
pub const DEPENDENCY_TYPE: (&str, &str) = (
    "case.dependency.type",
    "the named case is not a nonlinear static case: the dependent case is left out",
);
pub const DEPENDENCY_CYCLE: (&str, &str) = (
    "case.dependency.cycle",
    "the initial conditions form a cycle: all cases in it are left out",
);
pub const NONLINEAR_STEPS: (&str, &str) = (
    "case.nonlinear.multistep",
    "a nonlinear static case requires single-step load patterns: the case is left out",
);

fn solution_control_report<'a>(id: &'a str, reason: &'a str, cracked: bool) -> (&'a str, &'a str) {
    const CRACKED: &str = "nonlinear solution controls: OSAB's cases are linear or cracked";
    if cracked && reason == "nonlinear solution controls: not used" {
        let id = if id.starts_with("safe.") {
            "safe.case.nonlinear.solution"
        } else {
            "case.nonlinear.solution"
        };
        (id, CRACKED)
    } else {
        (id, reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::keyword::tokenize;

    static RULE: KeywordRule = KeywordRule {
        section: "S",
        keyword: "LINEASSIGN",
        id: "t.line",
        positional: Positional::Free,
        status: Status::Map,
        keys: &[
            KeyRule::map("SECTION", "t.section", Arity::One, None),
            KeyRule::map("LENGTHOFFI", "t.offi", Arity::One, Some(Dim::Length)),
            KeyRule::ignore(
                "MAXSTASPC",
                "t.stations",
                Arity::One,
                "output stations only",
            ),
            KeyRule::drop("PARTIAL", "t.partial", Arity::Many, "end moments differ"),
            KeyRule::map("TYPE", "t.type", Arity::One, None),
        ],
    };

    fn record(line: &str) -> Record {
        let mut t = tokenize(line).unwrap();
        let k = t.remove(0);
        Record {
            line: 7,
            keyword: k.as_str().into(),
            tokens: t,
        }
    }

    #[test]
    fn reads_and_reports_leftovers() {
        let r = record(
            r#"LINEASSIGN "B1" "L1" SECTION "S1"LENGTHOFFI 250 MAXSTASPC 500 PARTIAL "M3I" 3 NEWKEY "x" 9 TYPE RIGID"#,
        );
        let units = Units::from_names("N", "MM", "C").unwrap();
        let mut report = Report::default();
        let mut rec = Rec::new(&r, "S", &RULE);
        rec.used(2);
        assert_eq!(rec.pos_text(0), Some("B1"));
        assert_eq!(rec.pos_text(1), Some("L1"));
        assert_eq!(rec.take_text("SECTION"), Some("S1"));
        assert_eq!(
            rec.take_number("LENGTHOFFI", &units, &mut report),
            Some(0.25)
        );
        assert_eq!(rec.take_text("TYPE"), Some("RIGID"));
        rec.object = Some("M1".into());
        rec.finish(&mut report);
        assert_eq!(report.ignored.len(), 1);
        assert_eq!(report.not_converted[0].objects, ["M1"]);
        assert_eq!(report.unknown.len(), 1);
        assert_eq!(
            (
                report.unknown[0].key.as_str(),
                report.unknown[0].value.as_str(),
                report.unknown[0].line
            ),
            ("NEWKEY", "x 9", 7)
        );
        assert!(report.internal.is_empty());
    }

    #[test]
    fn a_map_key_left_over_is_an_internal_error() {
        let r = record(r#"LINEASSIGN "B1" "L1" SECTION "S1""#);
        let mut report = Report::default();
        let mut rec = Rec::new(&r, "S", &RULE);
        rec.used(1);
        rec.finish(&mut report);
        assert_eq!(report.internal.len(), 1);
        assert_eq!(
            report.unknown.len(),
            1,
            "the second positional token was not used"
        );
    }

    #[test]
    fn positional_shapes() {
        static AREA: KeywordRule = KeywordRule {
            section: "A",
            keyword: "AREA",
            id: "t.area",
            positional: Positional::Area,
            status: Status::Map,
            keys: &[],
        };
        let r = record(r#"AREA "W1"  PANEL  4  "7"  "8"  "8"  "7"  1  1  0  0"#);
        let rec = Rec::new(&r, "A", &AREA);
        assert_eq!(rec.pos.len(), 11);
        static LINE: KeywordRule = KeywordRule {
            section: "L",
            keyword: "LINE",
            id: "t.l",
            positional: Positional::Fixed(5),
            status: Status::Map,
            keys: &[],
        };
        let r = record(r#"LINE  "C1"  COLUMN  "1"  "1"  1"#);
        assert_eq!(Rec::new(&r, "L", &LINE).pos.len(), 5);
    }
}
