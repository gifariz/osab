//! Unit extra-force recovery for one nonlinear link direction (fast modal history, S7).
//!
//! Computes the results of a unit extra force `s_i = 1` in one link direction with zero joint
//! displacements and no external loads, via `LinkU1::FrozenCorrection(1.0)`.

use super::Recover;
use crate::dof::NDF;
use crate::model::Id;
use crate::results::CaseResults;
use crate::structure::laws::{Corrections, LinkU1};

impl Recover<'_> {
    /// Results of a unit extra force in `linear_links[link_idx]` along local direction `dir`
    /// (`0..6` = `U1..R3`) with zero displacements and no applied loads.
    ///
    /// Call with `.with_inertia(&inertia)` when the link's extra force modifies tied-joint inertia
    /// in the modes' part.
    pub(crate) fn link_extra(
        &self,
        id: Id,
        link_idx: usize,
        dir: usize,
        stories_too: bool,
    ) -> CaseResults {
        let structure = self.structure;
        let model = structure.model;
        let n_nodes = model.nodes.len();
        let make = |k: crate::later::Kind| self.at_run.contains(&k);
        use crate::later::Kind;

        let u = vec![0.0; n_nodes * NDF];
        let nodal = vec![0.0; n_nodes * NDF];
        let fixed = vec![[0.0; 12]; self.frames.len()];
        let elem_loads = vec![Vec::new(); self.frames.len()];
        let shell_loads = vec![Vec::new(); model.areas.len()];
        let applied_member = Vec::new();
        let corrections = Corrections {
            fibers: Default::default(),
            links: vec![(link_idx, dir, LinkU1::FrozenCorrection(1.0))],
            joints: vec![0.0; n_nodes * NDF],
        };

        let f = self.element_forces(&u, &fixed, elem_loads, Some(&corrections));
        let mut case = self.primary(
            id,
            None,
            &f,
            &u,
            &nodal,
            &applied_member,
            Some(&corrections),
        );
        if make(Kind::Frames) {
            case.frames = self.frame_results(&f);
        }
        if make(Kind::Shells) {
            case.shells = self.shell_results(&u);
        }
        if make(Kind::Stories) || stories_too {
            let shown = self.stage.map(|(v, _)| v.shown(&u));
            let disp_u = shown.as_deref().unwrap_or(&u);
            (case.joint_drifts, case.story_drifts, case.story_forces) =
                self.story_results(&f, disp_u, &shell_loads);
            case.diaphragm_cm = structure.cm_plan.motion(model, disp_u);
        }
        if make(Kind::Piers) {
            (case.pier_forces, case.spandrel_forces) = self.pier_results(&f, &shell_loads);
        }
        case
    }
}
