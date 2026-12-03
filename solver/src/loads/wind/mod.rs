//! Automatic wind loads by a building code (docs/phases/AUTO_WIND_STUDY.md): ASCE 7-16 wind on the vertical
//! projected area of the building, exposure from the extents of its diaphragms, turned into joint loads.
//!
//! Map. The rules below come in this order: ASCE 7-16 (pressures, the story forces, the four load cases),
//! the force on a rigid and on a semi-rigid diaphragm, exposure from areas, ASCE 7-22, KDS 41 12 00. This
//! file then holds, in order: a wind pattern's steps and story range (`WindCode`); the modes a flexible
//! building needs (`Dynamics`, `needs_modes`); each diaphragm level's exposure (`exposed`, `exposures`);
//! the story forces of one wind (`story_forces`, which hands KDS to `kds.rs`); the joint loads of one
//! step (`joint_loads_and_rows`); the tests. The other files: `profile.rs` the pressure with height and
//! its sums over a story as a simple span, `asce.rs` the ASCE exposure constants and leeward Cp,
//! `kds.rs` the KDS story forces, gust factors and pressure coefficients, `kds_dynamic.rs` the KDS
//! across-wind and torsional loads and the response, `areas.rs` exposure from areas and frames and the
//! spread over a semi-rigid diaphragm's joints.
//!
//! Velocity pressure qz = 0.00256 Kz Kzt Kd Ke V² psf (V in mph; section 26.10), Kz = 2.01 (z / zg)^(2/α)
//! with z at least 15 ft (zg and α by exposure category B, C, D, Table 26.11-1), z measured from the bottom
//! story. Wall pressures (section 27.3): windward q(z) G Cp, leeward qh G Cp (qh at the top story); Cp
//! windward 0.8, leeward from L/B (Figure 27.3-1: -0.5 up to 1, -0.3 at 2, -0.2 from 4, linear between),
//! L/B the smallest depth / width of the diaphragms in the story range, or both given.
//!
//! Each story level gets, for each of its diaphragms, the diaphragm's width at right angles to the wind
//! times: the windward pressure of the story below as on a simple span between the two levels (its top
//! reaction, ∫ q(z) (z − zb) / h dz, in 20 slices by the midpoint rule) and of the story above likewise (its
//! bottom reaction), and the leeward
//! pressure over half of each story. The bottom story's level gets only the story above it, the top story's
//! only the story below it, plus a parapet: windward 1.5 ∫ q dz over the parapet and leeward 1.0 qp hp, qp
//! at the top of the parapet (section 27.3.4).
//!
//! The four load cases of Figure 27.3-8, for the wind at angle θ (Px) and at θ − 90° (Py): 1, Px; 2, 0.75
//! Px with a moment 0.75 e1 B Px; 3, 0.75 (Px + Py); 4, 0.563 (Px + Py) with 0.563 (e1 Bx Px + e2 By Py)
//! (B the width at right angles to each). All twelve as one pattern: one step each, in a fixed order.
//!
//! A rigid diaphragm takes its force at the middle of its joints' extents across and along the wind
//! through the constraint. A semi-rigid diaphragm's force goes to some of its joints: the width across the
//! wind is cut into m = min(n - 1, 9) equal steps (n the diaphragm's joints of the model: the mesh step's
//! joints neither count nor take wind), m + 1 slots from one extreme
//! to the other; each joint goes to its nearest slot (on the edge between two, the lower one) and each
//! slot's most windward joint is loaded (so joints on one line along the wind load only the most windward
//! one). The loaded joints, in order across the wind, get half the distance to their neighbours on both
//! sides, the outermost half the distance to their one neighbour; when the line through the middle of the
//! extents is a slot edge (m odd), its most windward and its most leeward joint each take half the
//! distance to one neighbouring loaded joint. The force acts at the middle of the loaded joints across the wind (the
//! centre of those shares), and the moment is added as forces along the wind in proportion to the share
//! times the distance across the wind from that centre. Joints in no diaphragm get no wind.
//!
//! Exposure from areas instead: every area given a pressure coefficient Cp takes p = q G Cp normal to it,
//! along its local 3 (a positive Cp pushes along +3), as forces at its own corner joints (also when it is
//! meshed): each corner gets p at that corner times its share of the area (a triangle's corners a third
//! each; a quad's the integral of the corner's bilinear shape function). Windward areas take q at the
//! corner's height above the bottom story, leeward ones qh at the top story; a corner below the bottom
//! story takes none. The angle and the load cases play no part.
//!
//! ASCE 7-22 (docs/phases/AUTO_WIND_722_STUDY.md): the same rules with Kd moved from qz to the pressures
//! (sections 26.10, 27.3: the same product), Kz = 2.41 (z / zg)^(2/α) with 7-22's α and zg (Table 26.11-1),
//! and a second pair of user pressure coefficients for the second wind (at the angle − 90° in cases 3 and 4;
//! in all cases, the steps at the angle + 90° take it for their own wind and the first pair for theirs).
//!
//! KDS 41 12 00:2022 (docs/phases/AUTO_WIND_KDS_STUDY.md; rigid buildings, the general procedure, exposure from
//! the diaphragms; the reference program's results where they differ from the code): V0 in m/s, VH = V0 KD
//! Kzr(H) Kzt Iw, qH = ½ 1.225 VH² N/m² (Eqns. 5.5-1, 5.5-2; Kzr of Tables 5.5-2, 5.5-3 by terrain A to D), H
//! the height of the story range. Gust factor GD = 1 + 4 γD √BD (Eqn. 5.6-2) with the turbulence intensity
//! 0.1 (H/zg)^(−α−0.05) at H also under zb (the code: at zb there) and B the width across the wind at the top
//! level. Wall pressures qH GD Cpe (Eqn. 5.2-2): windward 0.8 kz (+0.05 when D/B > 1), kz by height (Table
//! 5.7-1), leeward 0.5 (0.35 when D/B > 1), D/B the smallest of the diaphragms in range; on the same simple
//! spans as above. Parapet: qH GD (Cpe1 at the top + 1.0) times its area (the code: qp (+1.5, −1.0) without
//! GD). Terrain D with H above zb: the leeward terms times (0.97 / 0.98)² (the code: none).

pub use crate::model::lateral::wind::{
    AreaCp, CornerLoad, Exposure, ExposureFrom, ExposureWidth, Face, WindAutoLoad, WindCode,
    WindStandard, WindStep,
};

mod areas;
mod asce;
mod kds;
mod kds_dynamic;
mod profile;

pub use areas::{frame_loads, resolve_areas};
pub use kds::{kds_dimensions, kds_gust_flexible, kds_gust_rigid};
pub use kds_dynamic::{kds_response, response, ResponseInputs};

use areas::{corner_joint_loads, spread};
use asce::leeward_cp;
use kds::kds_story_forces;
use kds_dynamic::kds_across_torsion;
use profile::Profile;

use crate::model::{Id, Model};

/// psf in N/m².
const PSF: f64 = 47.880_258_980_335_84;

impl WindCode {
    /// The number of steps. KDS: one per sign of its across-wind and torsional loads (1, 2 or 4).
    /// ASCE: the twelve of all cases, or the pattern's own case.
    pub fn steps(&self) -> usize {
        if self.standard == WindStandard::Kds41 {
            let torsion = self.torsion && self.high_rise;
            return 1 << (usize::from(self.across) + usize::from(torsion));
        }
        if self.all_cases {
            12
        } else {
            1
        }
    }

    /// Step k: the pattern's own case, or the k-th of the twelve.
    pub fn step(&self, k: usize) -> WindStep {
        let s = |case, angle, e1, e2| WindStep {
            case,
            angle,
            e1,
            e2,
            across: 0.0,
            torsion: 0.0,
        };
        let (a, b, e1, e2) = (self.angle, self.angle + 90.0, self.e1, self.e2);
        if self.standard == WindStandard::Kds41 {
            // The reference program's order: the across-wind load's sign first, then the torsion's (5.13.2).
            let sign = |bit: usize| if k & bit == 0 { 1.0 } else { -1.0 };
            let torsion = self.torsion && self.high_rise;
            let (across, torsion) = match (self.across, torsion) {
                (true, true) => (sign(1), sign(2)),
                (true, false) => (sign(1), 0.0),
                (false, true) => (0.0, sign(1)),
                (false, false) => (0.0, 0.0),
            };
            return WindStep {
                across,
                torsion,
                ..s(1, a, 0.0, 0.0)
            };
        }
        if !self.all_cases {
            return s(self.case, a, e1, e2);
        }
        match k.min(11) {
            0 => s(1, a, 0.0, 0.0),
            1 => s(1, b, 0.0, 0.0),
            2 => s(2, a, e1, 0.0),
            3 => s(2, a, -e1, 0.0),
            4 => s(2, b, e2, 0.0),
            5 => s(2, b, -e2, 0.0),
            6 => s(3, a, 0.0, 0.0),
            7 => s(3, b, 0.0, 0.0),
            8 => s(4, a, e1, e2),
            9 => s(4, a, -e1, -e2),
            10 => s(4, b, e2, e1),
            _ => s(4, b, -e2, -e1),
        }
    }

    /// The story levels from the bottom story to the top story, as (index into `model.stories`, height
    /// above the bottom story). `None` when a named story is missing or there are no stories.
    pub fn range(&self, model: &Model) -> Option<Vec<(usize, f64)>> {
        // A named story's index, or `fallback` when none is named.
        let find = |id: &Option<Id>, fallback: usize| -> Option<usize> {
            match id {
                Some(name) => model.stories.iter().position(|story| &story.id == name),
                None => Some(fallback),
            }
        };
        let n = model.stories.len();
        if n < 2 {
            return None;
        }
        let top = find(&self.top_story, n - 1)?;
        let bottom = find(&self.bottom_story, 0)?;
        let bottom_z = model.stories[bottom].z;
        Some(
            (bottom..=top)
                .map(|s| (s, model.stories[s].z - bottom_z))
                .collect(),
        )
    }
}

/// The modal case's part in a flexible building's wind: the modes and the joints' assembled masses.
pub struct Dynamics<'a> {
    /// The modes of the modal case.
    pub modes: &'a [DynMode],
    /// Each joint's assembled mass (UX to RZ).
    pub masses: &'a [[f64; 6]],
}

/// One mode for a flexible building's wind: its frequency (Hz), participation factors and the X, Y motion of every
/// joint of the analysis model.
pub struct DynMode {
    /// The frequency (Hz).
    pub frequency: f64,
    /// The participation factors (UX to RZ).
    pub participation: [f64; 6],
    /// Each joint's X and Y motion in the mode.
    pub shape: Vec<[f64; 2]>,
}

/// Whether a model's wind loads need the modes (a flexible building by KDS 41 12 00): its patterns' or, once the
/// patterns are made into the cases' loads (the analysis model has no patterns left), its load sets'.
pub fn needs_modes(model: &Model) -> bool {
    model
        .load_patterns
        .iter()
        .any(|p| p.wind.as_ref().is_some_and(WindCode::needs_modes))
        || model
            .load_sets()
            .any(|c| c.auto_wind.iter().any(|w| w.code.needs_modes()))
}

impl WindCode {
    /// The user's frequency of the mode along a direction (degrees): along X or along Y, whichever is nearer.
    fn user_frequency(&self, angle: f64) -> Option<f64> {
        let (s, c) = angle.to_radians().sin_cos();
        if s.abs() > c.abs() {
            self.frequency_y
        } else {
            self.frequency_x
        }
    }

    /// A flexible building's gust factor, or a high-rise building's across-wind or torsional load.
    fn needs_modes(&self) -> bool {
        (self.flexible && self.gd.is_none())
            || (self.high_rise && (self.across || self.torsion))
            || self.response
    }
}

/// What the notes print of one wind: qh (model units), the leeward Cp, the gust factor.
struct WindNotes {
    /// The velocity pressure at the top (model units).
    qh: f64,
    /// The leeward pressure coefficient.
    cpl: f64,
    /// The gust factor.
    gust: f64,
    /// A flexible building whose modes give no along-wind mode: the rigid gust factor was used.
    rigid_fallback: bool,
}

/// A diaphragm level's exposure for one wind direction: width, depth, and the point the force acts at.
#[derive(Clone, Copy)]
struct Exposed {
    /// The width at right angles to the wind.
    width: f64,
    /// The depth along the wind.
    depth: f64,
    /// Where the force acts, in X and Y.
    x: f64,
    y: f64,
}

/// A diaphragm level's exposure to the wind at `angle`: the user's exposure width for it if the pattern
/// gives exposure widths (`None` when it gives none for this level), otherwise its joints' extents
/// across and along the wind (`None` with no joints).
fn exposed(
    model: &Model,
    code: &WindCode,
    group: &crate::diaphragm::Level,
    angle: f64,
) -> Option<Exposed> {
    if !code.widths.is_empty() {
        return code
            .widths
            .iter()
            .find(|w| w.diaphragm == group.diaphragm && w.story.0 == group.story)
            .map(|w| Exposed {
                width: w.width,
                depth: w.depth,
                x: w.x,
                y: w.y,
            });
    }
    if group.joints.is_empty() {
        return None;
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    // The extents: least and most across the wind, then least and most along it.
    let mut bounds = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for &j in &group.joints {
        let n = &model.nodes[j];
        let across = -n.x * sin + n.y * cos;
        let along = n.x * cos + n.y * sin;
        bounds = [
            bounds[0].min(across),
            bounds[1].max(across),
            bounds[2].min(along),
            bounds[3].max(along),
        ];
    }
    // The middle of the extents across and along the wind, back in X and Y.
    let (across, along) = ((bounds[0] + bounds[1]) / 2.0, (bounds[2] + bounds[3]) / 2.0);
    Some(Exposed {
        width: bounds[1] - bounds[0],
        depth: bounds[3] - bounds[2],
        x: along * cos - across * sin,
        y: along * sin + across * cos,
    })
}

/// The story forces of the wind at `angle` (case 1, along the wind) on each diaphragm level in range:
/// (group index, force, width), and qh and the leeward Cp for the notes. `cp`: the user pressure
/// coefficients (windward, leeward) of this wind, if given.
fn story_forces(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
    cp: Option<(f64, f64)>,
    dynamics: Option<&Dynamics>,
) -> (Vec<(usize, f64, Exposed)>, WindNotes) {
    let top = levels.len() - 1;
    let at = exposures(model, groups, code, levels, angle);
    if code.standard == WindStandard::Kds41 {
        return kds_story_forces(model, groups, code, levels, at, angle, dynamics);
    }
    let profile = Profile::new(code, model);
    let h = levels[top].1;
    let qh = profile.q(h);
    // Windward and leeward Cp: the user's, or 0.8 and the leeward Cp from the smallest L/B.
    let (cpw, cpl) = match cp {
        Some((w, l)) => (w, l.abs()),
        _ => {
            let lb = at
                .iter()
                .filter(|a| a.2.width > 0.0)
                .map(|a| a.2.depth / a.2.width)
                .fold(f64::INFINITY, f64::min);
            (0.8, if lb.is_finite() { leeward_cp(lb) } else { 0.5 })
        }
    };
    let gust = code.gust;
    let out = at
        .into_iter()
        .map(|(li, gi, e)| {
            let z = levels[li].1;
            // Windward: the reactions of the stories below and above as simple spans; leeward: half of each.
            let mut windward = 0.0;
            let mut tributary = 0.0;
            if li > 0 {
                let a = levels[li - 1].1;
                windward += profile.reactions(a, z).1;
                tributary += (z - a) / 2.0;
            }
            if li < top {
                let b = levels[li + 1].1;
                windward += profile.reactions(z, b).0;
                tributary += (b - z) / 2.0;
            }
            let mut f = e.width * gust * (cpw * windward + cpl * qh * tributary);
            // The parapet at the top level: windward 1.5 ∫ q dz, leeward 1.0 q at its top.
            if li == top && code.parapet > 0.0 {
                let hp = code.parapet;
                let (lo, hi) = profile.reactions(z, z + hp);
                f += e.width * (1.5 * (lo + hi) + 1.0 * profile.q(z + hp) * hp);
            }
            (gi, f, e)
        })
        .collect();
    (
        out,
        WindNotes {
            qh,
            cpl,
            gust,
            rigid_fallback: false,
        },
    )
}

/// The diaphragm levels in range with their exposure to the wind at `angle`: (level, group, exposure).
fn exposures(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
) -> Vec<(usize, usize, Exposed)> {
    let mut at = Vec::new();
    for (li, &(s, _)) in levels.iter().enumerate() {
        let name = &model.stories[s].id.0;
        for (gi, group) in groups.iter().enumerate() {
            if &group.story == name {
                if let Some(e) = exposed(model, code, group, angle) {
                    at.push((li, gi, e));
                }
            }
        }
    }
    at
}

/// The exposures as the diaphragms give them, the user's exposure widths left out.
fn auto_exposures(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
) -> Vec<(usize, usize, Exposed)> {
    if code.widths.is_empty() {
        return exposures(model, groups, code, levels, angle);
    }
    let mut without_widths = code.clone();
    without_widths.widths.clear();
    exposures(model, groups, &without_widths, levels, angle)
}

/// The joint loads of one automatic wind load, and a line for the notes.
pub fn joint_loads(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    load: &WindAutoLoad,
) -> Result<(crate::seismic::JointLoads, String), crate::Error> {
    joint_loads_and_rows(model, groups, load, None).map(|(l, s, ..)| (l, s))
}

/// [`joint_loads`], a warning for the notes (a flexible building given the rigid gust factor), and the forces per
/// story and diaphragm for the results (none with exposure from areas).
pub fn joint_loads_and_rows(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    load: &WindAutoLoad,
    dynamics: Option<&Dynamics>,
) -> Result<
    (
        crate::seismic::JointLoads,
        String,
        Option<String>,
        Vec<crate::results::LateralLoad>,
    ),
    crate::Error,
> {
    let code = &load.code;
    // Exposure from areas: forces at the areas' corners, no forces per diaphragm.
    if code.exposure_from != ExposureFrom::Diaphragms {
        // The frames' loads are frame loads of the case ([`frame_loads`]).
        return corner_joint_loads(model, load).map(|(l, s)| (l, s, None, Vec::new()));
    }
    let step = code.step(load.step);
    let levels = code.range(model).ok_or_else(|| {
        crate::Error::Invalid(format!(
            "load pattern {}: its stories are missing",
            load.pattern
        ))
    })?;
    // The unit vector of a direction (degrees).
    let unit_vector = |a: f64| {
        let (s, c) = a.to_radians().sin_cos();
        (c, s)
    };
    // The user pressure coefficients: the first pair for the wind at the pattern's angle, the second (if
    // given) for its second wind; a step of all cases at the angle + 90° the other way round.
    let pair = |w: Option<f64>, l: Option<f64>| w.zip(l);
    let first = pair(code.cp_windward, code.cp_leeward);
    let second = pair(code.cp_windward_second, code.cp_leeward_second).or(first);
    let turned = code.all_cases && (step.angle - code.angle - 90.0).abs() < 1e-9;
    let (cp_main, cp_other) = if turned {
        (second, first)
    } else {
        (first, second)
    };
    // The story forces of the wind at the step's angle, and for cases 3 and 4 of the second wind at
    // the angle − 90°.
    let (main, notes) = story_forces(model, groups, code, &levels, step.angle, cp_main, dynamics);
    let other = if step.case >= 3 {
        Some(
            story_forces(
                model,
                groups,
                code,
                &levels,
                step.angle - 90.0,
                cp_other,
                dynamics,
            )
            .0,
        )
    } else {
        None
    };
    // Unit vectors at the step's angle (u) and at the angle − 90° (v): the second wind of cases 3 and 4,
    // and the across-wind load of KDS.
    let (ux, uy) = unit_vector(step.angle);
    let (vx, vy) = unit_vector(step.angle - 90.0);
    // KDS 41 12 00: the across-wind and torsional loads of this step, and the high-rise scale factors.
    let kds = code.standard == WindStandard::Kds41 && !code.simplified;
    let (extra, missing) = if kds && (step.across != 0.0 || step.torsion != 0.0) {
        kds_across_torsion(model, groups, code, &levels, step.angle, dynamics, &main)
    } else {
        (Vec::new(), Vec::new())
    };
    let (scale_along, scale_across, scale_torsion) = if kds && code.high_rise {
        (code.scale_along, code.scale_across, code.scale_torsion)
    } else {
        (1.0, 1.0, 1.0)
    };
    // Per diaphragm level: Fx, Fy, Mz by the step's case and where they act, scaled as the load.
    let mut forces: Vec<(usize, f64, f64, f64, Exposed)> = Vec::new();
    for &(gi, f, e) in &main {
        let (fx, fy, mz) = match step.case {
            1 if kds => {
                let (across, torsion) = extra
                    .iter()
                    .find(|x| x.0 == gi)
                    .map_or((0.0, 0.0), |x| (x.1, x.2));
                let across = across * step.across * scale_across;
                (
                    f * scale_along * ux + across * vx,
                    f * scale_along * uy + across * vy,
                    torsion * step.torsion * scale_torsion,
                )
            }
            1 => (f * ux, f * uy, 0.0),
            2 => (0.75 * f * ux, 0.75 * f * uy, 0.75 * step.e1 * e.width * f),
            _ => {
                let (p, e2) = other
                    .iter()
                    .flatten()
                    .find(|o| o.0 == gi)
                    .map_or((0.0, e), |o| (o.1, o.2));
                // Cases 3 and 4: both winds at once, each times 0.75 (case 3) or 0.563 (case 4).
                let k = if step.case == 3 { 0.75 } else { 0.563 };
                let mz = if step.case == 4 {
                    k * (step.e1 * e.width * f + step.e2 * e2.width * p)
                } else {
                    0.0
                };
                (k * (f * ux + p * vx), k * (f * uy + p * vy), mz)
            }
        };
        forces.push((gi, fx * load.scale, fy * load.scale, mz * load.scale, e));
    }
    // To the joints: a rigid diaphragm's force at its master, a semi-rigid one's spread over its joints.
    let mut out: crate::seismic::JointLoads = Vec::new();
    let (mut sum_x, mut sum_y) = (0.0, 0.0);
    for &(gi, fx, fy, mz, e) in &forces {
        sum_x += fx;
        sum_y += fy;
        let group = &groups[gi];
        if group.joints.is_empty() {
            continue;
        }
        if !group.semi_rigid {
            let master = group.joints[0];
            let n = &model.nodes[master];
            out.push((
                master,
                [
                    fx,
                    fy,
                    0.0,
                    0.0,
                    0.0,
                    mz + (e.x - n.x) * fy - (e.y - n.y) * fx,
                ],
            ));
        } else {
            // Only the model's own joints take wind: the mesh step's joints in the floor (ids "~n") neither
            // count for the slots nor are loaded (probe wm: meshed floors load as unmeshed ones).
            let own: Vec<usize> = group
                .joints
                .iter()
                .copied()
                .filter(|&j| !model.nodes[j].id.0.starts_with('~'))
                .collect();
            let joints = if own.is_empty() { &group.joints } else { &own };
            out.extend(spread(model, joints, (e.x, e.y), fx, fy, mz));
        }
    }
    // qh as the code writes it (7-22: without Kd).
    let qh = match code.standard {
        WindStandard::Asce722 => notes.qh / code.kd,
        _ => notes.qh,
    };
    let line = if code.standard == WindStandard::Kds41 {
        format!(
            "Wind loads of {} ({}, at {}°): qH {:.6}, GD {:.6}, leeward Cpe {:.6}, Fx {:.4}, Fy {:.4}",
            load.pattern,
            code.standard.name(),
            step.angle,
            qh,
            notes.gust,
            notes.cpl,
            sum_x,
            sum_y
        )
    } else {
        format!(
            "Wind loads of {} ({}, step {}: case {} at {}°): qh {:.6}, leeward Cp {:.4}, Fx {:.4}, Fy {:.4}",
            load.pattern,
            code.standard.name(),
            load.step + 1,
            step.case,
            step.angle,
            qh,
            notes.cpl,
            sum_x,
            sum_y
        )
    };
    // The forces per story and diaphragm for the results.
    let rows = forces
        .iter()
        .map(|&(gi, fx, fy, mz, e)| crate::results::LateralLoad {
            pattern: load.pattern.clone(),
            story: Id(groups[gi].story.clone()),
            diaphragm: Some(groups[gi].diaphragm.clone()),
            fx,
            fy,
            mz,
            x: e.x,
            y: e.y,
        })
        .collect();
    // The warnings: the rigid gust factor used for a flexible building, loads left out for want of a mode.
    let mut warning = notes.rigid_fallback.then(|| {
        format!(
            "Warning: wind loads of {}: a flexible building, but the modal case gives no mode along the wind; the rigid building's gust factor GD {:.6} was used",
            load.pattern, notes.gust
        )
    });
    if !missing.is_empty() {
        let w = format!(
            "Warning: wind loads of {}: the modal case gives no mode for the {} load; it is left out",
            load.pattern,
            missing.join(" and ")
        );
        warning = Some(warning.map_or(w.clone(), |x| format!("{x}. {w}")));
    }
    Ok((out, line, warning, rows))
}

#[cfg(test)]
mod tests {
    use super::areas::corner_shares;
    use super::kds::{kds_peak, kds_terrain};
    use super::kds_dynamic::kds_torsion_resonance;
    use super::profile::reactions;
    use super::*;

    #[test]
    fn leeward_cp_follows_figure_27_3_1() {
        for (lb, cp) in [
            (0.5, 0.5),
            (1.0, 0.5),
            (1.2, 0.46),
            (2.0, 0.3),
            (3.0, 0.25),
            (4.0, 0.2),
            (9.0, 0.2),
        ] {
            assert!((leeward_cp(lb) - cp).abs() < 1e-12, "L/B {lb}");
        }
    }

    /// Probe wa's walls: a trapezoid (5 m at the bottom, 3 m at the top, 3 m high) gives its bottom corners
    /// 3.25 m² each and its top corners 2.75 m²; a triangle a third each; a rectangle drawn the other way
    /// round a quarter each, its normal turned.
    #[test]
    fn corner_shares_match_the_probe() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
        let (n, s) = corner_shares(&[
            [26.0, 0.0, 3.5],
            [26.0, 5.0, 3.5],
            [26.0, 5.0, 6.5],
            [26.0, 2.0, 6.5],
        ])
        .unwrap();
        assert!(close(n[0], 1.0), "{n:?}");
        for (got, want) in s.iter().zip([3.25, 3.25, 2.75, 2.75]) {
            assert!(close(*got, want), "{s:?}");
        }
        let (n, s) =
            corner_shares(&[[26.0, 0.0, 0.0], [26.0, 5.0, 0.0], [26.0, 5.0, 3.5]]).unwrap();
        assert!(
            close(n[0], 1.0) && s.iter().all(|v| close(*v, 8.75 / 3.0)),
            "{s:?}"
        );
        let (n, s) = corner_shares(&[
            [20.0, 0.0, 0.0],
            [20.0, 0.0, 3.5],
            [20.0, 5.0, 3.5],
            [20.0, 5.0, 0.0],
        ])
        .unwrap();
        assert!(
            close(n[0], -1.0) && s.iter().all(|v| close(*v, 4.375)),
            "{s:?}"
        );
        assert!(corner_shares(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).is_none());
    }

    /// ASCE 7-22: Kz at 15 ft is 2.41 (15 / zg)^(2/α) (C 0.851, D 1.035; Table 26.10-1 rounds to 0.85 and 1.03),
    /// and probe w22's roof force of the 5 m wide floor (V0: L/B 1.2, leeward Cp 0.46) is 11.4405 kN.
    #[test]
    fn asce722_kz_and_story_force_match_the_probe() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": []}"#,
        )
        .unwrap();
        let base = 0.00256 * 0.85 * 115f64.powi(2) * PSF / 1000.0; // Kd V² in kN/m², Kz 1
        for (exposure, kz) in [("C", 0.85115), ("D", 1.03505)] {
            let code: WindCode = serde_json::from_str(&format!(
                r#"{{"speed": 115, "exposure": "{exposure}", "standard": "asce7-22"}}"#
            ))
            .unwrap();
            let prof = Profile::new(&code, &model);
            assert!((prof.q(1.0) / base - kz).abs() < 1e-5, "{exposure}");
        }
        let code: WindCode =
            serde_json::from_str(r#"{"speed": 115, "standard": "asce7-22"}"#).unwrap();
        let prof = Profile::new(&code, &model);
        let f = 5.0 * 0.85 * (0.8 * prof.reactions(9.5, 12.5).1 + 0.46 * prof.q(12.5) * 1.5);
        assert!((f - 11.4405).abs() < 5e-5, "{f}");
    }

    /// A 12 x 5 floor of two areas, the wind along +Y (lines x 0, 6, 12 across it; m = 5, so the middle line
    /// x 6 is a slot edge) with the force point given off the middle, on the line x 0 (exposure widths): the
    /// middle line still splits (its windward and leeward joint a quarter each) and the line x 0 gives its
    /// share to its windward joint only.
    #[test]
    fn slots_split_the_middle_line_with_the_point_off_the_middle() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "frames": [], "supports": [],
                "nodes": [{"id": "A", "x": 0, "y": 0, "z": 3}, {"id": "B", "x": 6, "y": 0, "z": 3},
                          {"id": "C", "x": 12, "y": 0, "z": 3}, {"id": "D", "x": 0, "y": 5, "z": 3},
                          {"id": "E", "x": 6, "y": 5, "z": 3}, {"id": "F", "x": 12, "y": 5, "z": 3}]}"#,
        )
        .unwrap();
        let loads = spread(&model, &[0, 1, 2, 3, 4, 5], (0.0, 2.5), 0.0, 10.0, 0.0);
        let got = |j: usize| {
            loads
                .iter()
                .filter(|l| l.0 == j)
                .map(|l| l.1[1])
                .sum::<f64>()
        };
        for (j, want) in [(0, 2.5), (1, 2.5), (2, 2.5), (3, 0.0), (4, 2.5), (5, 0.0)] {
            assert!(
                (got(j) - want).abs() < 1e-12,
                "joint {j}: {} against {want}",
                got(j)
            );
        }
    }

    #[test]
    fn story_force_matches_the_probe() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": []}"#,
        )
        .unwrap();
        let code: WindCode = serde_json::from_str(r#"{"speed": 115}"#).unwrap();
        let prof = Profile::new(&code, &model);
        // 15 ft = 4.572 m: constant below.
        assert!((prof.q(1.0) - prof.q(4.572)).abs() < 1e-12);
        // A constant pressure: half to each end.
        let (bot, top) = prof.reactions(0.0, 3.0);
        assert!((bot - 1.5 * prof.q(0.0)).abs() < 1e-12 && (top - bot).abs() < 1e-12);
        // Exposure C, V 115 mph, Kd 0.85 at 12.5 m: 1.4455 kN/m² (probe w, leeward share).
        let qh = prof.q(12.5);
        assert!((qh - 1.44550).abs() < 1e-5, "{qh}");
        // Probe w, W0: the roof of a 5 m wide floor, 3 m story below (L/B 1.2, leeward Cp 0.46): 11.4802 kN.
        let top = prof.reactions(9.5, 12.5).1;
        let f = 5.0 * 0.85 * (0.8 * top + 0.46 * qh * 1.5);
        assert!((f - 11.4802).abs() < 5e-5, "{f}");
    }

    /// KDS 41 12 00 gust factors as the reference program reported them (probes kx, kt; 7 digits): under zb the
    /// turbulence at H (terrain A at 12.5 m: 3.559173; the code's, at zb, would be 3.1406), k = −0.33 when H < B
    /// (Y wind, B 12 m on a 32 m building: k stays 0.33; 12.5 m with B 12: 0.33), LH above 30 m.
    #[test]
    fn kds_gust_factor_matches_the_reference() {
        for (t, h, b, gd) in [
            (Exposure::A, 12.5, 5.0, 3.559173),
            (Exposure::B, 12.5, 5.0, 2.539219),
            (Exposure::C, 12.5, 5.0, 2.10862),
            (Exposure::D, 12.5, 5.0, 1.873816),
            (Exposure::B, 6.0, 5.0, 2.929714),
            (Exposure::D, 3.5, 5.0, 2.097742),
            (Exposure::B, 32.0, 5.0, 2.138763),
            (Exposure::B, 32.0, 12.0, 2.116996),
            (Exposure::C, 20.0, 5.0, 1.986504),
        ] {
            let g = kds_gust_rigid(t, h, b);
            assert!((g - gd).abs() < 1e-6, "{t:?} H {h} B {b}: {g}");
        }
    }

    /// The KDS flexible gust factor (probe kf, the 32 m tower) gives the program's GD (terrain B, X wind: the X mode
    /// 0.8204 Hz, beta 0.955097, M 400.871 t, M* 194.276 t, damping 0.01: 2.316197 read back).
    #[test]
    fn kds_flexible_gust_factor_is_near_the_reference() {
        let vh = 30.0 * 0.45 * 32f64.powf(0.22);
        let g = kds_gust_flexible(
            Exposure::B,
            32.0,
            5.0,
            0.820392,
            0.955097,
            400.8708 / 194.27564,
            0.01,
            vh,
        );
        assert!((g - 2.316197).abs() < 5e-6, "{g}");
    }

    /// KDS 41 12 00 on probe kx's tower (12 x 5 m, stories 3.5, 3, 3, 3 m), wind along X, terrain B, V0 30: qH =
    /// ½ 1.225 (30 × 0.81)² = 361.675 N/m², GD 2.539219, D/B 2.4 so 0.85 and 0.35; the roof's force 8.265 kN
    /// (pattern XB, 7.5 m² of wall at 0.8277 kN/m²).
    #[test]
    fn kds_story_force_matches_the_probe() {
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": [],
                "stories": [{"id": "Base", "z": 0}, {"id": "S1", "z": 3.5}, {"id": "S2", "z": 6.5}, {"id": "S3", "z": 9.5},
                            {"id": "S4", "z": 12.5}]}"#,
        )
        .unwrap();
        let code: WindCode = serde_json::from_str(
            r#"{"speed": 30, "exposure": "B", "kd": 1, "standard": "kds41-12-00"}"#,
        )
        .unwrap();
        let levels = code.range(&model).unwrap();
        let at = (1..5)
            .map(|li| {
                let e = Exposed {
                    width: 5.0,
                    depth: 12.0,
                    x: 6.0,
                    y: 2.5,
                };
                (li, li - 1, e)
            })
            .collect();
        let (out, notes) = kds_story_forces(&model, &[], &code, &levels, at, 0.0, None);
        assert!((notes.qh - 0.361675).abs() < 1e-6, "{}", notes.qh);
        assert!((notes.gust - 2.539219).abs() < 1e-6 && notes.cpl == 0.35);
        let roof = out.last().unwrap().1;
        assert!((roof - 8.265351).abs() < 1e-5, "{roof}");
    }

    /// The torsional load with its resonant part against the reference results' generated moments (study S2,
    /// sweep probe: a 32 m tower of eight 4 m stories, 5 m wide across an X wind, mode nT 0.9069 Hz, betaT 0.94798,
    /// Itot / IT* = 10646.2042 / 5163.2233): the moments at the roof, at 16 m and at 4 m (kN m) of four patterns,
    /// terrains A to C, B / D 0.42 to 1.43 (both branches of Table 5.10-1), V0 26 and 37 m/s, typed heights 32 and
    /// 46 m.
    #[test]
    fn kds_torsion_resonance_matches_the_reference() {
        let (n, beta, ratio) = (0.9069104190552456, 0.94798158914, 10646.2042 / 5163.2232895);
        let hs: f64 = 32.0;
        // (terrain, V0, typed height, B, D, moments at 32, 16 and 4 m)
        let cases = [
            (
                Exposure::B,
                26.0,
                32.0,
                5.0,
                12.0,
                [3.484798299533227, 6.969501605786149, 6.974106247399746],
            ),
            (
                Exposure::B,
                26.0,
                32.0,
                5.0,
                3.5,
                [13.388610578252923, 26.830707323820327, 26.941416122641495],
            ),
            (
                Exposure::A,
                26.0,
                32.0,
                5.0,
                12.0,
                [1.7820112668425627, 3.5641490935438465, 3.565544598315687],
            ),
            (
                Exposure::C,
                37.0,
                46.0,
                4.0,
                6.0,
                [10.834196782170416, 21.84346292140503, 22.100393159710897],
            ),
        ];
        for (t, v0, ht, b, d, want) in cases {
            let (alpha, zb, zg, _, c) = kds_terrain(t);
            let vh = v0 * c * hs.powf(alpha);
            let qh = 0.5 * 1.225 * vh * vh;
            let r = b / d;
            let m0 = 1.8 * kds_peak(n) * (0.04 * r * r + 0.02) * qh * 25.0 * hs / ht / 1000.0;
            let m = |z: f64| {
                m0 * (1.0
                    + kds_torsion_resonance(r, n * d / vh, beta, ratio, z, ht, zb, zg, alpha, 0.01))
                .sqrt()
            };
            let at = |level: f64| {
                let mut f = reactions(m, level - 4.0, level).1;
                if level < hs {
                    f += reactions(m, level, level + 4.0).0;
                }
                f
            };
            for (z, w) in [32.0, 16.0, 4.0].into_iter().zip(want) {
                let got = at(z);
                assert!(
                    ((got - w) / w).abs() < 1e-9,
                    "{t:?} {b} x {d}, {z} m: {got} against {w}"
                );
            }
        }
    }

    /// The wind response at the top (5.14, the code text) on study S4's base model: probe HT's 32 m tower, 5 m
    /// across and 12 m along an X wind, V0 30 m/s, terrain B, its modes (along X 0.82039 Hz, M* 194.2756 t, beta
    /// 0.955097; across 0.79021 Hz, 183.0417 t; torsion 0.90691 Hz, betaT 0.94798, IT* 5163.2233 t m²), damping 0.01
    /// for the displacements and 0.015, 0.02, 0.025 for the accelerations. The along-wind values and the across-wind
    /// acceleration are the reference program's (they agree with the code); the across-wind displacement is the code
    /// text (the spectrum's exponent 0.8) and the torsional ones too (the code's size and lambda of the along-wind
    /// beta), both worked out by the study from the same inputs (the program: 2.872718e-6 rad, 1.005030e-5 rad/s²).
    #[test]
    fn kds_wind_response_matches_the_code() {
        let got = kds_response(&ResponseInputs {
            terrain: Exposure::B,
            v0: 30.0,
            kzt: 1.0,
            h: 32.0,
            b: 5.0,
            d: 12.0,
            along: (0.8203925344707395, 0.955097, 194.2756e3),
            across: Some((0.7902075604614877, 183.0417e3)),
            torsion: Some((0.9069104190552233, 5163.2233e3)),
            damping: [0.01; 3],
            damping_accel: [0.015, 0.02, 0.025],
        });
        let want = [
            0.012227041711002964,
            0.026852125632372586,
            0.022317619774671928,
            0.08619374511571899,
            0.0028650854007815207,
            0.010020871420641782,
        ];
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            let g = g.expect("a value");
            assert!(((g - w) / w).abs() < 1e-6, "value {k}: {g} against {w}");
        }
    }
}
