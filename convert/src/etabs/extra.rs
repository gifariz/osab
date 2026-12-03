//! The "extra" file: what an ETABS text model does not hold, read from the model through the program's API
//! after a run (`checks/convert_extra.py`, task A3, CONVERTER_PLAN.md "API extra"). `osab import --extra` gives
//! it to the import, which uses it where the text alone would leave something out:
//!
//! - **automatic lateral loads** of a pattern whose code OSAB does not build: the generated loads become user
//!   loads ([`pattern_loads`]);
//! - **code spectrum functions** OSAB does not read: the function's points;
//! - **frame sections** OSAB cannot hold (section designer, cold-formed, a catalogue section not in OSAB's
//!   list): the section's properties as a general section.
//!
//! The file is JSON in kN and m (spectrum functions: seconds and the function's own ordinates).

use osab_solver::model::{NodeLoad, WindLoad};
use osab_solver::Id;
use serde::Deserialize;

/// The file's `format`.
pub const FORMAT: &str = "osab-extra";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Extra {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub program: String,
    #[serde(default)]
    pub program_version: String,
    pub units: String,
    /// The model the file was read from (its file name).
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub functions: Vec<Function>,
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default)]
    pub patterns: Vec<Pattern>,
    /// Distributed frame loads the model holds over no length (its text writes them as whole-span loads).
    #[serde(default)]
    pub frame_loads_no_length: Vec<NoLengthLoad>,
    /// Numbers to check the import by (not used by it).
    #[serde(default)]
    pub check: Check,
}

/// A response spectrum function: its (period, value) points.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Function {
    pub name: String,
    pub points: Vec<[f64; 2]>,
}

/// A distributed frame load the model holds over no length: the frame (label, story), its pattern and value
/// (kN/m). The program applies nothing for it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NoLengthLoad {
    pub frame: String,
    pub story: String,
    pub pattern: String,
    pub value: f64,
}

/// A frame section's properties (m², m⁴).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Section {
    pub name: String,
    /// The program's kind of section (`SDSection`, `ColdC`, ...).
    #[serde(rename = "type", default)]
    pub kind: String,
    pub a: f64,
    pub as2: f64,
    pub as3: f64,
    pub j: f64,
    pub i22: f64,
    pub i33: f64,
    #[serde(default)]
    pub i23: f64,
    /// Weight per length (kN/m, before modifiers) of a section a frame uses, from the program's material list:
    /// each part of a section of several materials with its own weight; missing for a section no frame uses
    /// (and in files written before it).
    #[serde(default)]
    pub weight: Option<f64>,
}

/// An automatic lateral pattern's generated loads.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Pattern {
    pub name: String,
    /// `Seismic` or `Wind`.
    #[serde(rename = "type")]
    pub kind: String,
    pub code: String,
    pub steps: usize,
    pub loads: Vec<Load>,
}

/// One generated load: at a joint of the text (`joint` at `story`) or at a point of the analysis (a
/// diaphragm's point, a floor mesh point) on `story` and `diaphragm`; global axes.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Load {
    /// 1-based.
    pub step: usize,
    #[serde(default)]
    pub joint: Option<String>,
    #[serde(default)]
    pub story: Option<String>,
    #[serde(default)]
    pub diaphragm: Option<String>,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub z: f64,
    #[serde(default)]
    pub fx: f64,
    #[serde(default)]
    pub fy: f64,
    #[serde(default)]
    pub fz: f64,
    #[serde(default)]
    pub mx: f64,
    #[serde(default)]
    pub my: f64,
    #[serde(default)]
    pub mz: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Check {
    #[serde(default)]
    pub base_reactions: Vec<BaseReaction>,
    /// On request (`convert_extra.py --displacements`): every text joint's displacements.
    #[serde(default)]
    pub displacements: Vec<Displacement>,
}

/// The program's displacements of a text joint (`joint` at `story`) in a linear static case's step (0: a
/// single-step case): UX UY UZ RX RY RZ, global.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Displacement {
    pub case: String,
    #[serde(default)]
    pub step: usize,
    pub joint: String,
    pub story: String,
    pub u: [f64; 6],
}

/// The program's base reaction of a linear static case's step (0: a single-step case), about the origin.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BaseReaction {
    pub case: String,
    #[serde(default)]
    pub step: usize,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
    pub mx: f64,
    pub my: f64,
    pub mz: f64,
}

impl Extra {
    /// Reads the file's text: an extra file of this version, in kN and m.
    pub fn from_json(text: &str) -> Result<Extra, String> {
        let mut e: Extra =
            serde_json::from_str(text).map_err(|e| format!("not an extra file: {e}"))?;
        e.trim_names();
        if e.format != FORMAT {
            return Err(format!(
                "not an extra file (format {:?}, not {FORMAT:?})",
                e.format
            ));
        }
        if e.version != 1 {
            return Err(format!("extra file version {}: only 1 is read", e.version));
        }
        if e.units != "kN m" {
            return Err(format!(
                "extra file units {:?}: only \"kN m\" are read",
                e.units
            ));
        }
        Ok(e)
    }

    /// Names as the text reader gives them: without spaces before or after (the program's API returns some
    /// with trailing spaces, measured 2026-11-27: diaphragm names of a real model's generated loads).
    fn trim_names(&mut self) {
        let trim = |s: &mut String| {
            let t = s.trim();
            if t.len() != s.len() {
                *s = t.to_string();
            }
        };
        let trim_opt = |s: &mut Option<String>| {
            if let Some(v) = s {
                let t = v.trim();
                if t.len() != v.len() {
                    *v = t.to_string();
                }
            }
        };
        self.functions.iter_mut().for_each(|f| trim(&mut f.name));
        self.sections.iter_mut().for_each(|x| trim(&mut x.name));
        for p in &mut self.patterns {
            trim(&mut p.name);
            for l in &mut p.loads {
                trim_opt(&mut l.joint);
                trim_opt(&mut l.story);
                trim_opt(&mut l.diaphragm);
            }
        }
        for b in &mut self.check.base_reactions {
            trim(&mut b.case);
        }
        for l in &mut self.frame_loads_no_length {
            trim(&mut l.frame);
            trim(&mut l.story);
            trim(&mut l.pattern);
        }
    }

    pub fn function(&self, name: &str) -> Option<&Function> {
        self.functions
            .iter()
            .find(|f| f.name == name && !f.points.is_empty())
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn pattern(&self, name: &str) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.name == name)
    }
}

/// A text joint as the import made it: its node, its diaphragm (the joint's own, else a floor's through it)
/// and its plan position.
pub struct Joint {
    pub node: Id,
    pub diaphragm: Option<Id>,
    pub x: f64,
    pub y: f64,
}

/// A pattern's generated loads as OSAB loads.
#[derive(Debug, Default)]
pub struct Placed {
    /// At text joints: all six components (each of its own step on a multi-step pattern).
    pub node_loads: Vec<NodeLoad>,
    /// User story loads at their points, one set per step: on a rigid diaphragm through the constraint (the
    /// moment moved with the force), on a semi-rigid one into the floor element under the point by its shape
    /// functions; both keep the loads' resultant and moment.
    pub story_loads: Vec<WindLoad>,
    /// Loads that fit neither (reported): a description each.
    pub left: Vec<String>,
}

/// What lies at a generated load's point at its story of the model ([`pattern_loads`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Under {
    /// A level floor of one diaphragm: the point inside it or on its edge.
    Floor(Id),
    /// An edge between two joints at the story (a wall's top, a beam) through the point, `t` of the way from the
    /// first to the second.
    Edge(Id, Id, f64),
    /// Neither.
    Nothing,
}

/// Places a pattern's generated loads. Loads at text joints become joint loads (on a pattern of several steps,
/// each of its own step: all six components, at the joint, whether or not it is in a diaphragm); every other
/// load (at a point of the analysis: a rigid diaphragm's own point is a joint object the text does not hold, a
/// floor mesh point) a user story load on its story and diaphragm (the row's, else the story's only one, else
/// the one of the floor under the point), which carries Fx, Fy and Mz only. A load at a point of no floor that
/// lies on an edge between two joints at its story (a wall's mesh point at the floor's height) is shared to the
/// edge's ends by distance as joint loads, which keeps its resultant and its moment about any point.
/// `joint(label, story)` finds a text joint; `diaphragms(story)` the diaphragms at a story of the model;
/// `under(story, x, y)` what lies at a point of a story.
pub fn pattern_loads(
    p: &Pattern,
    joint: &dyn Fn(&str, &str) -> Option<Joint>,
    diaphragms: &dyn Fn(&str) -> Vec<Id>,
    under: &dyn Fn(&str, f64, f64) -> Under,
) -> Placed {
    let mut out = Placed::default();
    let scale = p
        .loads
        .iter()
        .flat_map(|l| [l.fx, l.fy, l.fz, l.mx, l.my, l.mz])
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    // Out-of-plane parts of a story load: round-off of the program's numbers counts as none.
    let tiny = |v: f64| v.abs() <= 1e-12 * scale;
    for l in &p.loads {
        let at = joint_of(l, joint);
        let story = l.story.clone().unwrap_or_default();
        if let Some(j) = &at {
            // At a text joint: a joint load (of its step, on a pattern of several).
            out.node_loads.push(NodeLoad {
                node: j.node.clone(),
                fx: l.fx,
                fy: l.fy,
                fz: l.fz,
                mx: l.mx,
                my: l.my,
                mz: l.mz,
                step: if p.steps > 1 { l.step.max(1) } else { 0 },
            });
            continue;
        }
        let place = format!("({:.4}, {:.4}) at {story}", l.x, l.y);
        if !(tiny(l.fz) && tiny(l.mx) && tiny(l.my)) {
            out.left.push(format!(
                "step {}: {place}, with Fz, Mx or My (a story load has none)",
                l.step
            ));
            continue;
        }
        let mut diaphragm = l
            .diaphragm
            .clone()
            .map(Id)
            .or_else(|| at.as_ref().and_then(|j| j.diaphragm.clone()))
            .or_else(|| match diaphragms(&story).as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            });
        if diaphragm.is_none() && !story.is_empty() {
            match under(&story, l.x, l.y) {
                Under::Floor(d) => diaphragm = Some(d),
                Under::Edge(a, b, t) => {
                    let step = if p.steps > 1 { l.step.max(1) } else { 0 };
                    for (node, s) in [(a, 1.0 - t), (b, t)] {
                        out.node_loads.push(NodeLoad {
                            node,
                            fx: s * l.fx,
                            fy: s * l.fy,
                            fz: s * l.fz,
                            mx: s * l.mx,
                            my: s * l.my,
                            mz: s * l.mz,
                            step,
                        });
                    }
                    continue;
                }
                Under::Nothing => {}
            }
        }
        let Some(diaphragm) = diaphragm.filter(|_| !story.is_empty()) else {
            out.left
                .push(format!("step {}: {place}, on no diaphragm", l.step));
            continue;
        };
        let (x, y) = at.as_ref().map_or((l.x, l.y), |j| (j.x, j.y));
        out.story_loads.push(WindLoad {
            story: Id(story),
            diaphragm,
            fx: l.fx,
            fy: l.fy,
            mz: l.mz,
            x,
            y,
            set: l.step.max(1),
            ..Default::default()
        });
    }
    // A step with no load at all still counts: an empty load keeps the pattern's steps.
    let last = out.story_loads.iter().map(|w| w.set).max().unwrap_or(0);
    if p.steps > 1 && last < p.steps {
        if let Some(w) = out.story_loads.first() {
            out.story_loads.push(WindLoad {
                story: w.story.clone(),
                diaphragm: w.diaphragm.clone(),
                x: w.x,
                y: w.y,
                set: p.steps,
                ..Default::default()
            });
        }
    }
    out
}

fn joint_of(l: &Load, joint: &dyn Fn(&str, &str) -> Option<Joint>) -> Option<Joint> {
    joint(l.joint.as_deref()?, l.story.as_deref()?)
}
