//! Multi-tower texts (`$ TOWERS`, `$ STORIES - IN SEQUENCE FROM TOP - FOR EACH TOWER`): OSAB has no towers, so
//! a text whose towers' stories can be read as one set of stories is read as one model.
//!
//! Each tower lists its stories from the top (the first story line of a tower names it with `TOWER "t"`, the
//! lines after it belong to the same tower), and every object names its story as `"t-s"` (tower, hyphen, story;
//! measured on the program's text of a two-tower model, 2026-11-27). The stories of all towers are merged by
//! elevation: one story per level, named as the first tower that has the level names it; then every `"t-s"`
//! token becomes that story's name, the grid systems' `TOWER` keys are taken out, and the text is read as a
//! single-tower one. Refused (with the reason): a story name at two elevations, two names at one level that
//! collide with another level's, two towers' bases at different elevations, or two towers' objects of the same
//! kind with the same label at one level (they would become one object).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::text::keyword::{KeywordFile, Record, Section, Token};
use crate::ImportError;

/// The section of the towers and the one of their stories.
pub const TOWERS: &str = "TOWERS";
pub const TOWER_STORIES: &str = "STORIES - IN SEQUENCE FROM TOP - FOR EACH TOWER";
const STORIES: &str = "STORIES - IN SEQUENCE FROM TOP";

/// Object records that name a label and a story (the label first, the story second): two towers' objects must
/// not meet at one label and level.
const OBJECTS: [(&str, &str); 4] = [
    ("POINT ASSIGNS", "POINTASSIGN"),
    ("LINE ASSIGNS", "LINEASSIGN"),
    ("AREA ASSIGNS", "AREAASSIGN"),
    ("LINK ASSIGNS", "LINKASSIGN"),
];

fn text(t: &Token) -> &str {
    t.as_str()
}

fn value_after<'a>(r: &'a Record, key: &str) -> Option<&'a Token> {
    r.tokens
        .windows(2)
        .find(|w| w[0].is_word() && w[0].as_str() == key)
        .map(|w| &w[1])
}

/// A story of one tower: its name, elevation and record (the first tower's is kept).
struct Level {
    name: String,
    z: f64,
    record: Record,
}

/// The towers' stories, by tower in the file's order, from the top.
fn tower_levels(section: &Section) -> Result<Vec<(String, Vec<Level>)>, ImportError> {
    let mut towers: Vec<(String, Vec<Record>)> = Vec::new();
    for r in &section.records {
        if let Some(t) = value_after(r, "TOWER") {
            towers.push((text(t).to_string(), Vec::new()));
        }
        match towers.last_mut() {
            Some((_, records)) => records.push(r.clone()),
            None => {
                return Err(ImportError::Towers(format!(
                    "line {}: a story before any tower",
                    r.line
                )))
            }
        }
    }
    let mut out = Vec::new();
    for (tower, records) in towers {
        let Some(base) = records.last() else { continue };
        let mut z = value_after(base, "ELEV")
            .and_then(Token::number)
            .unwrap_or(0.0);
        let mut levels = vec![Level {
            name: base.tokens.first().map_or("", text).to_string(),
            z,
            record: base.clone(),
        }];
        for r in records.iter().rev().skip(1) {
            z = match (
                value_after(r, "HEIGHT").and_then(Token::number),
                value_after(r, "ELEV").and_then(Token::number),
            ) {
                (Some(h), _) => z + h,
                (None, Some(e)) => e,
                (None, None) => z,
            };
            levels.push(Level {
                name: r.tokens.first().map_or("", text).to_string(),
                z,
                record: r.clone(),
            });
        }
        levels.reverse();
        out.push((tower, levels));
    }
    Ok(out)
}

/// A record with `key value` taken out.
fn without_key(r: &Record, key: &str) -> Record {
    let mut tokens = Vec::new();
    let mut skip = false;
    for (i, t) in r.tokens.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if t.is_word() && t.as_str() == key && i + 1 < r.tokens.len() {
            skip = true;
            continue;
        }
        tokens.push(t.clone());
    }
    Record {
        tokens,
        ..r.clone()
    }
}

/// The text read as one tower, and the notes on it; `None` when the text has no towers.
/// The text read as one tower ([`one_tower`]): the text, the notes, and each `"t-s"` name with its story (for
/// names given elsewhere, such as the extra file's).
pub type OneTower = (KeywordFile, Vec<String>, HashMap<String, String>);

pub fn one_tower(file: &KeywordFile) -> Result<Option<OneTower>, ImportError> {
    let Some(section) = file.section(TOWER_STORIES) else {
        return Ok(None);
    };
    let towers = tower_levels(section)?;
    if towers.is_empty() {
        return Err(ImportError::Towers("the towers have no stories".into()));
    }
    // Levels within a millionth of the building's height are one level.
    let (lo, hi) = towers
        .iter()
        .flat_map(|(_, l)| l.iter().map(|l| l.z))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| {
            (a.min(z), b.max(z))
        });
    let tol = 1e-6 * (hi - lo).abs().max(1.0);
    let base = towers[0].1.last().map_or(0.0, |l| l.z);
    if towers
        .iter()
        .any(|(_, l)| l.last().is_some_and(|b| (b.z - base).abs() > tol))
    {
        return Err(ImportError::Towers(
            "the towers' bases lie at different elevations: their stories are not one set".into(),
        ));
    }
    // One story per level: the first tower's name and record there.
    let mut merged: Vec<Level> = Vec::new();
    let mut at: HashMap<(String, String), String> = HashMap::new();
    let mut same = true;
    for (k, (tower, levels)) in towers.iter().enumerate() {
        if k > 0 {
            let first = &towers[0].1;
            same &= levels.len() == first.len()
                && levels
                    .iter()
                    .zip(first)
                    .all(|(a, b)| a.name == b.name && (a.z - b.z).abs() <= tol);
        }
        for l in levels {
            let name = match merged.iter().find(|m| (m.z - l.z).abs() <= tol) {
                Some(m) => m.name.clone(),
                None => {
                    if merged.iter().any(|m| m.name == l.name) {
                        return Err(ImportError::Towers(format!(
                            "story {} lies at two elevations in different towers: their stories are not one set",
                            l.name
                        )));
                    }
                    merged.push(Level {
                        name: l.name.clone(),
                        z: l.z,
                        record: l.record.clone(),
                    });
                    l.name.clone()
                }
            };
            at.insert((tower.clone(), l.name.clone()), name);
        }
    }
    // From the top, the base last; heights between the merged levels.
    merged.sort_by(|a, b| b.z.total_cmp(&a.z));
    let mut stories = Section::new(STORIES);
    stories.line = section.line;
    for (i, l) in merged.iter().enumerate() {
        let mut r = without_key(&l.record, "TOWER");
        // The same stories in every tower: the first tower's lines as written.
        if same {
            stories.records.push(r);
            continue;
        }
        if let Some(below) = merged.get(i + 1) {
            r = without_key(&without_key(&r, "ELEV"), "HEIGHT");
            r.tokens.push(Token::Word("HEIGHT".into()));
            r.tokens.push(Token::Number(format!("{}", l.z - below.z)));
        }
        stories.records.push(r);
    }
    // `"t-s"` -> the merged story's name.
    let qualified: HashMap<String, &String> = at
        .iter()
        .map(|((t, s), name)| (format!("{t}-{s}"), name))
        .collect();
    let mut out = KeywordFile {
        header: file.header.clone(),
        sections: Vec::new(),
        bad_lines: file.bad_lines.clone(),
    };
    let mut renamed = 0usize;
    let mut seen: HashMap<(&str, String, String), String> = HashMap::new();
    let mut shared: BTreeMap<&str, usize> = BTreeMap::new();
    for s in &file.sections {
        if s.name == TOWERS {
            continue;
        }
        if s.name == TOWER_STORIES {
            out.sections.push(stories.clone());
            continue;
        }
        let mut s2 = s.clone();
        for r in &mut s2.records {
            let mut tower_of: Option<String> = None;
            for t in &mut r.tokens {
                if let Token::Text(v) = t {
                    if let Some(name) = qualified.get(v.as_str()) {
                        tower_of = towers
                            .iter()
                            .map(|(tw, _)| tw)
                            .find(|tw| v.starts_with(&format!("{tw}-")))
                            .cloned();
                        *v = (*name).clone();
                        renamed += 1;
                    }
                }
            }
            if r.keyword == "GRIDSYSTEM" && value_after(r, "TOWER").is_some() {
                *r = without_key(r, "TOWER");
            }
            if let (Some(tw), Some(&(sec, _))) = (
                tower_of,
                OBJECTS
                    .iter()
                    .find(|(sec, kw)| *sec == s.name && *kw == r.keyword),
            ) {
                if let [label, story, ..] = r.tokens.as_slice() {
                    let key = (sec, text(label).to_string(), text(story).to_string());
                    match seen.get(&key) {
                        Some(other) if *other != tw => *shared.entry(sec).or_default() += 1,
                        Some(_) => {}
                        None => {
                            seen.insert(key, tw);
                        }
                    }
                }
            }
        }
        out.sections.push(s2);
    }
    if !shared.is_empty() {
        let list: Vec<String> = shared
            .iter()
            .map(|(sec, n)| format!("{n} in {}", sec.to_lowercase()))
            .collect();
        return Err(ImportError::Towers(format!(
            "two towers have objects of the same label at the same level ({}): read as one set of stories they \
             would become one object",
            list.join(", ")
        )));
    }
    let levels: HashSet<String> = merged.iter().map(|l| l.name.clone()).collect();
    let notes = vec![format!(
        "{} towers read as one model: {} ({} stories); {renamed} story names given by tower and story read as \
         the story; the grid systems' towers left out (OSAB has no towers)",
        towers.len(),
        if same {
            "every tower has the same stories".to_string()
        } else {
            "their stories merged by elevation".to_string()
        },
        levels.len()
    )];
    let names = qualified
        .iter()
        .map(|(q, s)| (q.clone(), (*s).clone()))
        .collect();
    Ok(Some((out, notes, names)))
}
