use super::{bad, unique};
use crate::model::{Id, Model};
use crate::Error;

impl Model {
    /// Group names are unique and every object in a group exists.
    pub fn check_groups(&self) -> Result<(), Error> {
        unique("group", self.groups.iter().map(|g| (&g.id, g)))?;
        use std::collections::HashSet;
        let nodes: HashSet<&Id> = self.nodes.iter().map(|n| &n.id).collect();
        let frames: HashSet<&Id> = self.frames.iter().map(|f| &f.id).collect();
        let links: HashSet<&Id> = self.links.iter().map(|l| &l.id).collect();
        let areas: HashSet<&Id> = self.areas.iter().map(|a| &a.id).collect();
        for g in &self.groups {
            let missing = g
                .nodes
                .iter()
                .find(|id| !nodes.contains(id))
                .or_else(|| g.frames.iter().find(|id| !frames.contains(id)))
                .or_else(|| g.links.iter().find(|id| !links.contains(id)))
                .or_else(|| g.areas.iter().find(|id| !areas.contains(id)));
            if let Some(id) = missing {
                return Err(Error::Invalid(format!(
                    "group {}: unknown object {id}",
                    g.id
                )));
            }
        }
        Ok(())
    }
    /// Pier and spandrel label names are unique and every label given to an object is defined.
    pub fn check_labels(&self) -> Result<(), Error> {
        unique("pier label", self.pier_labels.iter().map(|l| (&l.id, l)))?;
        unique(
            "spandrel label",
            self.spandrel_labels.iter().map(|l| (&l.id, l)),
        )?;
        let objects = self
            .areas
            .iter()
            .map(|a| ("area", &a.id, &a.pier, &a.spandrel))
            .chain(
                self.frames
                    .iter()
                    .map(|f| ("frame", &f.id, &f.pier, &f.spandrel)),
            );
        for (what, id, pier, spandrel) in objects {
            if let Some(p) = pier
                .as_ref()
                .filter(|p| !self.pier_labels.iter().any(|l| &l.id == *p))
            {
                return Err(Error::Invalid(format!(
                    "{what} {id}: unknown pier label {p}"
                )));
            }
            if let Some(s) = spandrel
                .as_ref()
                .filter(|s| !self.spandrel_labels.iter().any(|l| &l.id == *s))
            {
                return Err(Error::Invalid(format!(
                    "{what} {id}: unknown spandrel label {s}"
                )));
            }
        }
        Ok(())
    }
    pub(super) fn check_stories(&self) -> Result<(), Error> {
        unique("diaphragm", self.diaphragms.iter().map(|d| (&d.id, d)))?;
        if self
            .diaphragms
            .iter()
            .any(|d| d.id.0 == crate::diaphragm::NO_DIAPHRAGM)
        {
            return bad(format!(
                "a diaphragm may not be called \"{}\": a joint's \"diaphragm\": \"{0}\" keeps it out of every diaphragm",
                crate::diaphragm::NO_DIAPHRAGM
            ));
        }
        unique("story", self.stories.iter().map(|s| (&s.id, s)))?;
        self.check_groups()?;
        self.check_labels()?;
        if self.stories.windows(2).any(|w| w[1].z <= w[0].z) {
            return bad(
                "stories: levels must be listed from the lowest up, each higher than the last"
                    .into(),
            );
        }
        crate::diaphragm::levels(self)?;
        Ok(())
    }
}
