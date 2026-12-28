//! Construction operations refer to drawn groups until meshing.
use super::{is_zero, Id, LoadCase, Model, NodeLoad};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

// Keep malformed numbers until validation can identify the case and stage.
fn number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_f64()
        .unwrap_or(f64::NAN))
}
// Keep malformed string fields until validation can name the stage and group.
fn opt_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(value.as_str().unwrap_or("").to_owned()))
}
type Other = BTreeMap<String, serde_json::Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero", deserialize_with = "number")]
    pub days: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<StageAdd>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<StageGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub change: Vec<StageChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<StageLoad>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<StageParts>,
    #[serde(flatten)]
    pub other: Other,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageAdd {
    pub group: Id,
    #[serde(default, skip_serializing_if = "is_zero", deserialize_with = "number")]
    pub age: f64,
    #[serde(flatten)]
    pub other: Other,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageGroup {
    pub group: Id,
    #[serde(flatten)]
    pub other: Other,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageChange {
    pub group: Id,
    pub section: Id,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "opt_string"
    )]
    pub loads: Option<String>,
    #[serde(flatten)]
    pub other: Other,
}
impl StageChange {
    /// Whether this section change drops earlier member loads and weight on the changed elements.
    pub fn drop_loads(&self) -> bool {
        self.loads.as_deref() == Some("drop")
    }
}
fn one() -> f64 {
    1.
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageLoad {
    pub pattern: Id,
    #[serde(
        default = "one",
        skip_serializing_if = "is_one",
        deserialize_with = "number"
    )]
    pub scale: f64,
    #[serde(default)]
    pub on: LoadOn,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied: Option<Box<StageApplied>>,
    #[serde(flatten)]
    pub other: Other,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoadOn {
    All,
    Added,
    Group(Id),
    #[default]
    #[serde(skip)]
    Missing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StageApplied {
    pub loads: LoadCase,
    pub joints: Vec<NodeLoad>,
    pub self_weight: f64,
    pub areas: Vec<Id>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StageParts {
    pub add: Vec<PartList>,
    pub remove: Vec<PartList>,
    pub change: Vec<PartList>,
    pub loads: Vec<Option<PartList>>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartList {
    pub frames: Vec<Id>,
    pub areas: Vec<Id>,
    pub links: Vec<Id>,
    pub nodes: Vec<Id>,
}
impl PartialEq for StageApplied {
    fn eq(&self, other: &Self) -> bool {
        serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }
}
pub type Object = (&'static str, Id);
/// Borrowed sets of a [`PartList`]'s objects for O(1) membership checks.
pub struct PartSet<'a> {
    frames: HashSet<&'a Id>,
    areas: HashSet<&'a Id>,
    links: HashSet<&'a Id>,
}
impl PartSet<'_> {
    pub fn contains(&self, kind: &str, id: &Id) -> bool {
        match kind {
            "frame" => self.frames.contains(id),
            "area" => self.areas.contains(id),
            "link" => self.links.contains(id),
            _ => false,
        }
    }
}
impl PartList {
    pub fn objects(&self) -> impl Iterator<Item = Object> + '_ {
        [
            ("frame", &self.frames),
            ("area", &self.areas),
            ("link", &self.links),
        ]
        .into_iter()
        .flat_map(|(k, list)| list.iter().map(move |id| (k, id.clone())))
    }
    pub fn set(&self) -> PartSet<'_> {
        PartSet {
            frames: self.frames.iter().collect(),
            areas: self.areas.iter().collect(),
            links: self.links.iter().collect(),
        }
    }
}

impl Stage {
    pub fn label(&self, index: usize) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("Stage {}", index + 1))
    }
    pub fn resolve(&self, m: &Model) -> Result<StageParts, String> {
        if let Some(p) = &self.parts {
            if (p.add.len(), p.remove.len(), p.change.len(), p.loads.len())
                != (
                    self.add.len(),
                    self.remove.len(),
                    self.change.len(),
                    self.loads.len(),
                )
            {
                return Err("stage parts do not match the operations".into());
            }
            return Ok(p.clone());
        }
        let group = |id: &Id, op: &str| -> Result<PartList, String> {
            let list = if let Some(g) = m.groups.iter().find(|g| g.id == *id) {
                PartList {
                    frames: g.frames.clone(),
                    areas: g.areas.clone(),
                    links: g.links.clone(),
                    nodes: g.nodes.clone(),
                }
            } else if id.0 == "All" {
                PartList {
                    frames: m.frames.iter().map(|f| f.id.clone()).collect(),
                    areas: m.areas.iter().map(|a| a.id.clone()).collect(),
                    links: m.links.iter().map(|l| l.id.clone()).collect(),
                    nodes: m.nodes.iter().map(|n| n.id.clone()).collect(),
                }
            } else if id.0.eq_ignore_ascii_case("All") {
                return Err(format!("unknown group {id} (\"All\" names every object)"));
            } else {
                return Err(format!("unknown group {id}"));
            };
            if !op.is_empty()
                && list.frames.is_empty()
                && list.links.is_empty()
                && list.areas.is_empty()
            {
                return Err(format!("group {id} has no frame, area or link to {op}"));
            }
            Ok(list)
        };
        Ok(StageParts {
            add: self
                .add
                .iter()
                .map(|x| group(&x.group, "add"))
                .collect::<Result<_, _>>()?,
            remove: self
                .remove
                .iter()
                .map(|x| group(&x.group, "remove"))
                .collect::<Result<_, _>>()?,
            change: self
                .change
                .iter()
                .map(|x| group(&x.group, "change"))
                .collect::<Result<_, _>>()?,
            loads: self
                .loads
                .iter()
                .map(|x| match &x.on {
                    LoadOn::Group(id) => group(id, "").map(Some),
                    _ => Ok(None),
                })
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(Default)]
pub struct Built {
    pub there: BTreeSet<Object>,
    pub added: BTreeSet<Object>,
    pub changed: BTreeMap<Object, String>,
    /// Case id in which each changed object last changed its section (set by [`Model::built_before`]).
    pub changed_case: BTreeMap<Object, Id>,
}
impl Built {
    /// Inventory of every object that has a section (an unstaged nonlinear case from zero).
    pub fn all_with_section(model: &Model) -> Self {
        let mut there = BTreeSet::new();
        for f in &model.frames {
            if !f.is_null() {
                there.insert(("frame", f.id.clone()));
            }
        }
        for a in &model.areas {
            if !a.is_null() && !a.opening {
                there.insert(("area", a.id.clone()));
            }
        }
        for l in &model.links {
            if !l.id.0.starts_with("~tie") {
                there.insert(("link", l.id.clone()));
            }
        }
        Self {
            there,
            ..Default::default()
        }
    }

    pub fn advance(&mut self, p: &StageParts, name: &str) -> Result<(), String> {
        self.added.clear();
        let mut seen = BTreeSet::new();
        for (op, parts) in [
            ("remove", &p.remove),
            ("change", &p.change),
            ("add", &p.add),
        ] {
            for obj in parts.iter().flat_map(PartList::objects) {
                let (kind, id) = &obj;
                if !seen.insert(obj.clone()) {
                    return Err(format!("{kind} {id} is in two operations"));
                }
                if op == "add" {
                    if !self.there.insert(obj.clone()) {
                        return Err(format!("{kind} {id} is already there"));
                    }
                    self.added.insert(obj);
                } else if !self.there.contains(&obj) {
                    return Err(format!("{kind} {id} is not there to {op}"));
                } else if op == "remove" {
                    self.there.remove(&obj);
                } else {
                    self.changed_case.remove(&obj);
                    self.changed.insert(obj, name.to_owned());
                }
            }
        }
        Ok(())
    }
    pub fn acts(&self, on: &LoadOn, group: Option<&PartSet<'_>>, obj: &Object) -> bool {
        self.there.contains(obj)
            && match on {
                LoadOn::All => true,
                LoadOn::Added => self.added.contains(obj),
                LoadOn::Group(_) => group.is_some_and(|g| g.contains(obj.0, &obj.1)),
                LoadOn::Missing => false,
            }
    }
}
impl LoadCase {
    pub fn stage_patterns(&self) -> impl Iterator<Item = &Id> {
        self.nonlinear
            .iter()
            .flat_map(|n| n.stages.iter().flatten())
            .flat_map(|s| s.loads.iter().map(|l| &l.pattern))
    }
}

impl LoadCase {
    pub fn stages(&self) -> &[Stage] {
        self.nonlinear
            .as_ref()
            .and_then(|n| n.stages.as_deref())
            .unwrap_or_default()
    }
    pub fn stages_mut(&mut self) -> &mut [Stage] {
        self.nonlinear
            .as_mut()
            .and_then(|n| n.stages.as_deref_mut())
            .unwrap_or_default()
    }
}
impl Model {
    /// The case `c` starts from (`continue_from` or `stiffness_from`), if any.
    pub fn case_source(c: &LoadCase) -> Option<&Id> {
        c.nonlinear
            .as_ref()
            .and_then(|n| n.continue_from.as_ref())
            .or(c.stiffness_from.as_ref())
    }

    /// Static end beneath a direct history, including any intermediate histories.
    pub fn staged_history_source<'a>(&'a self, mut id: &'a Id) -> Option<&'a Id> {
        for _ in 0..self.history_cases.len() {
            let Some(prev) = self.history_cases.iter().find(|h| &h.id == id) else {
                break;
            };
            id = prev.continue_from.as_ref()?;
        }
        self.chain_has_staged(id).then_some(id)
    }

    /// Whether load case `id` is a staged case or its `continue_from`/`stiffness_from` chain
    /// holds a staged case.
    pub fn chain_has_staged(&self, id: &Id) -> bool {
        let mut seen = HashSet::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            if !seen.insert(cid) {
                return false;
            }
            let Some(c) = self.load_cases.iter().find(|c| &c.id == cid) else {
                return false;
            };
            if c.nonlinear.as_ref().is_some_and(|n| n.stages.is_some()) {
                return true;
            }
            cur = Self::case_source(c);
        }
        false
    }

    /// The inventory of built objects at the start of `case`, walking `continue_from` and
    /// `stiffness_from`: after a staged case's last stage, or every object with a section after
    /// an unstaged nonlinear case from zero. `None` when `case` starts from zero.
    pub fn built_before(&self, case: &LoadCase) -> Option<Built> {
        let prev_id = Self::case_source(case)?;
        let mut seen = HashSet::new();
        seen.insert(&case.id);
        self.built_after_id(prev_id, &mut seen)
    }

    /// Inventory at the end of load case `id`.
    pub fn built_after(&self, id: &Id) -> Option<Built> {
        let mut seen = HashSet::new();
        self.built_after_id(id, &mut seen)
    }

    fn built_after_id<'a>(&'a self, id: &'a Id, seen: &mut HashSet<&'a Id>) -> Option<Built> {
        if !seen.insert(id) {
            return None;
        }
        let c = self.load_cases.iter().find(|c| &c.id == id)?;
        let mut built = match Self::case_source(c) {
            Some(prev) => self.built_after_id(prev, seen)?,
            None if c.nonlinear.as_ref().is_some_and(|n| n.stages.is_some()) => Built::default(),
            None => Built::all_with_section(self),
        };
        for (i, s) in c.stages().iter().enumerate() {
            let parts = s.resolve(self).ok()?;
            let label = s.label(i);
            built.advance(&parts, &label).ok()?;
            for obj in parts.change.iter().flat_map(PartList::objects) {
                built.changed_case.insert(obj, c.id.clone());
            }
        }
        Some(built)
    }

    pub fn stage_loads(&self) -> impl Iterator<Item = &StageApplied> {
        self.load_cases
            .iter()
            .flat_map(LoadCase::stages)
            .flat_map(|s| &s.loads)
            .filter_map(|l| l.applied.as_deref())
    }
    /// A staged case has no loads of its own. Split the two sets of mutable
    /// borrows so its children never alias a case yielded by the iterator.
    pub(crate) fn split_cases(cases: &mut [LoadCase]) -> (Vec<&mut LoadCase>, Vec<&mut LoadCase>) {
        let mut plain = Vec::new();
        let mut staged = Vec::new();
        for c in cases {
            if c.stages().is_empty() {
                plain.push(c)
            } else {
                staged.extend(
                    c.stages_mut()
                        .iter_mut()
                        .flat_map(|s| &mut s.loads)
                        .filter_map(|l| l.applied.as_deref_mut().map(|a| &mut a.loads)),
                )
            }
        }
        (plain, staged)
    }
}

impl Model {
    /// The first staged predecessor, across any intervening static load cases.
    pub(crate) fn previous_stages<'a>(&'a self, case: &LoadCase) -> Option<&'a LoadCase> {
        let mut id = case.nonlinear.as_ref()?.continue_from.as_ref()?;
        for _ in 0..self.load_cases.len() {
            let from = self.load_cases.iter().find(|c| &c.id == id)?;
            if !from.stages().is_empty() {
                return Some(from);
            }
            id = from.nonlinear.as_ref()?.continue_from.as_ref()?;
        }
        None
    }
}

impl LoadCase {
    /// Whether a staged case with time effects goes on from this one, also with static cases between.
    pub(crate) fn has_timed_follower(&self, model: &Model) -> bool {
        model.load_cases.iter().any(|c| {
            c.nonlinear.as_ref().is_some_and(|n| n.timed())
                && model.previous_stages(c).is_some_and(|p| p.id == self.id)
        })
    }
}
