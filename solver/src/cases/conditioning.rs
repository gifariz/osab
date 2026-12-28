//! The run log's conditioning lines (`crate::log`): the equations that lost the most digits in a factorization,
//! by joint and direction, and the mended ones; what a nonlinear case's tangents showed.

use crate::log::RunLog;
use crate::model::DOF_NAMES;
use crate::nonlinear::FactorRecord;
use crate::numerics::sparse::{Factor, Mended};
use crate::structure::Structure;

/// Equation `eq` as its joint and direction ("12 UX").
pub(crate) fn equation_name(structure: &Structure, eq: usize) -> String {
    let (node, d) = structure.map.locate(eq);
    format!("{} {}", structure.model.nodes[node].id, DOF_NAMES[d])
}

/// About how many of the 16 significant digits a pivot ratio d / K_jj lost.
fn digits(ratio: f64) -> f64 {
    if ratio > 0.0 && ratio.is_finite() {
        (-ratio.log10()).clamp(0.0, 16.0)
    } else {
        16.0
    }
}

/// The equations that lost the most digits, as "12 UX 10.3, 14 RZ 8.1" (most first).
pub(crate) fn worst_names(structure: &Structure, worst: &[(f64, usize)]) -> String {
    worst
        .iter()
        .map(|&(r, eq)| format!("{} {:.1}", equation_name(structure, eq), digits(r)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The mended equations, as "12 UX (16 digits lost)" each, at most `MOST` of them and how many more.
pub(crate) fn mended_names(structure: &Structure, mended: &[Mended]) -> String {
    const MOST: usize = 20;
    let mut names: Vec<String> = mended
        .iter()
        .take(MOST)
        .map(|m| {
            format!(
                "{} {:.1}",
                equation_name(structure, m.equation),
                m.digits_lost()
            )
        })
        .collect();
    if mended.len() > MOST {
        names.push(format!("and {} more", mended.len() - MOST));
    }
    names.join(", ")
}

impl RunLog {
    /// The conditioning of one factor `what` (its worst equations, its mended ones).
    pub(crate) fn factor(
        &self,
        structure: &Structure,
        what: &str,
        factor: &Factor,
        mended: &[Mended],
    ) {
        if !self.is_on() {
            return;
        }
        let worst = factor.worst_equations();
        self.conditioning(|| {
            if worst.is_empty() {
                format!("{what}: no pivot below its diagonal")
            } else {
                format!(
                    "{what}: digits lost (of 16) at {}",
                    worst_names(structure, worst)
                )
            }
        });
        if !mended.is_empty() {
            self.conditioning(|| {
                format!(
                    "{what}: no stiffness (mended) at {}",
                    mended_names(structure, mended)
                )
            });
        }
    }
}

impl RunLog {
    /// The conditioning of the tangents of a case solved step by step (`what`: which case), from what its
    /// factors kept ([`FactorRecord`]).
    pub(crate) fn factor_record(&self, structure: &Structure, what: &str, record: &FactorRecord) {
        if !self.is_on() || record.factorizations == 0 {
            return;
        }
        self.conditioning(|| {
            let mut parts = vec![format!("{} tangent(s) factorized", record.factorizations)];
            if !record.failed.is_empty() {
                let at: Vec<String> = record
                    .failed
                    .iter()
                    .map(|&eq| equation_name(structure, eq))
                    .collect();
                parts.push(format!(
                    "{} could not be (a pivot nearly zero at {})",
                    record.failed.len(),
                    at.join(", ")
                ));
            }
            if let Some((most, first)) = record.most_negative {
                parts.push(format!(
                    "{} with negative pivots (at most {most}, the first at {})",
                    record.with_negative,
                    equation_name(structure, first)
                ));
            }
            if !record.worst.is_empty() {
                parts.push(format!(
                    "digits lost (of 16) at {}",
                    worst_names(structure, &record.worst)
                ));
            }
            if !record.mended.is_empty() {
                parts.push(format!(
                    "no stiffness (mended) at {}",
                    mended_names(structure, &record.mended)
                ));
            }
            format!("{what}: {}", parts.join("; "))
        });
    }
}
