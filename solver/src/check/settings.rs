use super::bad;
use crate::model::Model;
use crate::Error;

impl Model {
    pub(super) fn check_settings(&self) -> Result<(), Error> {
        let lim = self.angle_limits();
        if !(lim.column > 0.0 && lim.beam_floor > 0.0 && lim.column + lim.beam_floor <= 90.0) {
            return bad(
                "angle_limits: column and beam_floor must be > 0 degrees and add up to 90 or less"
                    .into(),
            );
        }
        if let Some(k) = self.beam_torsion_factor {
            if !(k > 0.0 && k.is_finite()) {
                return bad(format!("beam_torsion_factor must be > 0 (it is {k})"));
            }
        }
        if let Some(t) = self.merge_tolerance {
            if !(t > 0.0 && t.is_finite()) {
                return bad(format!("merge_tolerance must be > 0 (it is {t})"));
            }
        }
        Ok(())
    }
}
