use std::collections::HashMap;

use osab_solver::{Id, Model};

use super::Meshed;

/// Piers and spandrels come from the objects (their corners, stories and order); the solver sums
/// the forces of their elements: an area's shell elements, a frame's pieces.
pub(super) fn wall_sections(model: &Model, m: &mut Meshed) {
    if model.pier_labels.is_empty() && model.spandrel_labels.is_empty() {
        return;
    }
    let mut notes = Vec::new();
    let mut found = osab_solver::piers::sections(model, &mut notes);
    let mut elements: HashMap<&Id, Vec<Id>> = HashMap::new();
    for a in &m.model.areas {
        if let Some(p) = m.parent.get(&a.id) {
            elements.entry(p).or_default().push(a.id.clone());
        }
    }
    let pieces: HashMap<&Id, &Vec<Id>> = m.pieces.iter().map(|(f, p)| (f, p)).collect();
    for w in &mut found {
        w.areas = w
            .areas
            .iter()
            .flat_map(|a| elements.get(a).cloned().unwrap_or_default())
            .collect();
        w.frames = w
            .frames
            .iter()
            .flat_map(|f| match pieces.get(f) {
                Some(p) => (*p).clone(),
                None => vec![f.clone()],
            })
            .collect();
    }
    m.model.wall_sections = Some(found);
    m.notes.extend(notes);
}
