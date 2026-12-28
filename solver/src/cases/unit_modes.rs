//! The modes' results at unit amplitude: each mode of a modal case made into
//! results through the recovery, at the frames' output stations (`crate::recovery::stations`), and laid side by
//! side, values
//! x modes. The spectrum cases combine them; the history cases sum them with their modal coordinates. Moved here
//! as it was in the spectrum cases (the same operations in the same order).

use crate::combine;
use crate::dof::NDF;
use crate::recovery::Recover;
use crate::results::{CaseResults, ModalResults};

/// The modes' results at unit amplitude: the template of a result (an envelope's frame), and the values of
/// every mode, value by value (`by_value[p * m + i]`: value p of mode i), `m` modes.
pub(crate) struct UnitModes {
    pub(crate) template: CaseResults,
    pub(crate) by_value: Vec<f64>,
    pub(crate) m: usize,
}

/// The results of every mode of `modal` (at least one) at unit amplitude; `eccentric`: the stories kind made
/// whatever kinds the run makes.
pub(crate) fn unit_modes(
    recover: &Recover,
    modal: &ModalResults,
    eccentric: bool,
    n_nodes: usize,
    masses: &[[f64; NDF]],
) -> UnitModes {
    let structure = recover.structure;
    let mut template: Option<CaseResults> = None;
    let mut unit: Vec<Vec<f64>> = Vec::with_capacity(modal.modes.len());
    for mode in &modal.modes {
        let mut u = vec![0.0f64; n_nodes * NDF];
        for (n, d) in mode.shape.iter().enumerate() {
            u[n * NDF..n * NDF + NDF].copy_from_slice(&d.values.as_array());
        }
        structure.followers.place(&mut u);
        // At unit amplitude K phi = lambda M phi. A static Ritz mode has no inertia.
        let inertia = if mode.static_mode {
            Vec::new()
        } else {
            recover.tied_mass(masses, |k| -mode.eigenvalue * u[k])
        };
        let r = recover.with_inertia(&inertia).case(
            modal.id.clone(),
            None,
            u,
            vec![0.0; n_nodes * NDF],
            vec![[0.0; 12]; structure.frames.len()],
            vec![Vec::new(); structure.frames.len()],
            vec![Vec::new(); structure.model.areas.len()],
            Vec::new(),
            eccentric,
            false,
        );
        unit.push(combine::values(&r));
        template.get_or_insert_with(|| combine::envelope_template(&r));
    }
    let template = template.expect("the modal case has a mode");
    // Value by value, the modes side by side.
    let m = unit.len();
    let mut by_value = vec![0.0f64; unit[0].len() * m];
    for (i, v) in unit.iter().enumerate() {
        for (p, x) in v.iter().enumerate() {
            by_value[p * m + i] = *x;
        }
    }
    drop(unit);
    UnitModes {
        template,
        by_value,
        m,
    }
}
