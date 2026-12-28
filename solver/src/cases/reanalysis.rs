//! Repeated solves of one model with updated element modifiers.

use crate::model::{AreaModifiers, FrameModifiers, Model};
use crate::prepare::prepare;
use crate::recovery::RecoveryPlan;
use crate::results::CaseResults;
use crate::run::setup::Setup;
use crate::run::{analyze_with, require_linear_cases, solve_setup};
use crate::structure::build::ReusedStructure;
use crate::timing::Clock;
use crate::{Error, Results, RunOptions};

/// Keeps setup between bending changes. Solves that change other inputs use the full setup.
pub struct Reanalysis<'m> {
    /// The model as given, for the full set-up.
    source: &'m Model,
    /// The model prepared once (see [`prepare`]), with the modifiers set since.
    prepared: Model,
    /// The notes the preparation made, at the head of every solve's notes.
    notes: Vec<String>,
    /// The run settings of every solve.
    options: RunOptions,
    /// Whether the next solve reuses the kept set-up. Off for a model with a modal case: the full set-up
    /// handles a modal case that fails (it analyses the rest again without it) and leaves out the cases this
    /// version does not analyse, the reused one does not; nor does it keep the nonlinear static cases' laws.
    /// Turned off for good by any modifier change other than a bending one (see `set_modifiers`).
    reuse_bending: bool,
    /// The structure kept from the last solve (see [`ReusedStructure`]).
    structure: ReusedStructure,
    /// The recovery plan kept from the last solve (`None` before the first; see `Recover::reusing`).
    recovery: Option<RecoveryPlan>,
}

impl<'m> Reanalysis<'m> {
    /// Prepares the model once for repeated solves with bending changes.
    pub fn new(model: &'m Model, options: &RunOptions) -> Result<Self, Error> {
        require_linear_cases(model)?;
        let (prepared, notes) = prepare(model)?;
        Ok(Self {
            source: model,
            prepared,
            notes,
            options: options.clone(),
            reuse_bending: !model.has_modal()
                && crate::run::not_analysed(model).is_empty()
                && !model.load_cases.iter().any(|c| c.nonlinear.is_some()),
            structure: ReusedStructure::default(),
            recovery: None,
        })
    }

    /// Sets modifiers by their original area and frame indices.
    pub fn set_modifiers(
        &mut self,
        areas: &[(usize, AreaModifiers)],
        frames: &[(usize, FrameModifiers)],
    ) -> Result<(), Error> {
        for (i, modifiers) in areas {
            let area = self.prepared.areas.get(*i).ok_or_else(|| {
                Error::Invalid(format!("area modifier index {i} is out of range"))
            })?;
            if let Some(problem) = modifiers.problem() {
                return Err(Error::Invalid(format!("area {}: {problem}", area.id)));
            }
        }
        for (i, modifiers) in frames {
            let frame = self.prepared.frames.get(*i).ok_or_else(|| {
                Error::Invalid(format!("frame modifier index {i} is out of range"))
            })?;
            if let Some(problem) = modifiers.problem() {
                return Err(Error::Invalid(format!("frame {}: {problem}", frame.id)));
            }
        }
        // Each changed element is recorded for the next solve to make again. Reuse stays on only while every
        // change is to bending modifiers; once off it stays off (`&=`): the preparation and the kept parts were
        // made with the old values of the other modifiers (the weight modifiers reach the self-weight loads the
        // preparation made, the mass modifiers the kept masses), so from then on every solve takes the full
        // set-up with all the modifiers set.
        for &(i, modifiers) in areas {
            let old = &mut self.prepared.areas[i].modifiers;
            if !same_bits(old.as_array(), modifiers.as_array()) {
                self.structure.changed_areas.insert(i);
                self.reuse_bending &= area_only_bending_changed(old, &modifiers);
                *old = modifiers;
            }
        }
        for &(i, modifiers) in frames {
            let old = &mut self.prepared.frames[i].modifiers;
            if !same_bits(old.as_array(), modifiers.as_array()) {
                self.structure.changed_frames.insert(i);
                self.reuse_bending &= frame_only_bending_changed(old, &modifiers);
                *old = modifiers;
            }
        }
        if !self.reuse_bending {
            self.structure = ReusedStructure::default();
            self.recovery = None;
        }
        Ok(())
    }

    /// Solves with the current modifiers and the run's result selection. Each solve makes its own
    /// restraints, plating and factorization.
    pub fn solve(
        &mut self,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    ) -> Result<Results, Error> {
        // The ordinary path also prepares other modifier changes and handles modal failure retries.
        if !self.reuse_bending {
            let mut model = self.source.clone();
            for (area, updated) in model.areas.iter_mut().zip(&self.prepared.areas) {
                area.modifiers = updated.modifiers;
            }
            for (frame, updated) in model.frames.iter_mut().zip(&self.prepared.frames) {
                frame.modifiers = updated.modifiers;
            }
            return analyze_with(&model, &self.options, out);
        }

        let mut clock = Clock::new();
        let mut notes = self.notes.clone();
        let mut cache = std::mem::take(&mut self.structure);
        let mut setup = Setup::build_reusing(
            &self.prepared,
            &mut notes,
            &mut clock,
            &self.options,
            None,
            Some(&mut cache), // the kept structure (empty on the first solve)
        )?;
        let result = solve_setup(
            &mut setup,
            &self.options,
            out,
            &mut None,
            notes,
            &mut clock,
            Some(&mut self.recovery), // the kept recovery plan's slot (empty on the first solve)
        );
        if result.is_ok() {
            cache.save(setup.structure, setup.stiffness.blocks);
            self.structure = cache;
        }
        result
    }
}

/// Whether an area's modifiers `new` differ from `old` in the bending ones (m11, m22, m12) only: `old` with
/// `new`'s bending modifiers put in is `new`, bit for bit.
fn area_only_bending_changed(old: &AreaModifiers, new: &AreaModifiers) -> bool {
    same_bits(
        AreaModifiers {
            m11: new.m11,
            m22: new.m22,
            m12: new.m12,
            ..*old
        }
        .as_array(),
        new.as_array(),
    )
}

/// Whether a frame's modifiers `new` differ from `old` in the bending one (I33) only: `old` with `new`'s I33
/// put in is `new`, bit for bit.
fn frame_only_bending_changed(old: &FrameModifiers, new: &FrameModifiers) -> bool {
    same_bits(
        FrameModifiers {
            I33: new.I33,
            ..*old
        }
        .as_array(),
        new.as_array(),
    )
}

/// Whether two arrays of numbers are the same bit for bit.
fn same_bits<const N: usize>(a: [f64; N], b: [f64; N]) -> bool {
    a.map(f64::to_bits) == b.map(f64::to_bits)
}
