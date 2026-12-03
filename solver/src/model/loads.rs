use crate::model::{is_zero_u, Id};
use serde::{Deserialize, Serialize};

/// Uniform load on an area: `q` force per area, in global X/Y/Z or local 1/2/3.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AreaLoad {
    pub area: Id,
    pub dir: LoadDir,
    pub q: f64,
}

/// A shell load set: a downward pressure (force / area) for each of its load patterns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellLoadSet {
    pub id: Id,
    pub loads: Vec<SetLoad>,
}

/// One pattern's pressure in a shell load set (downward: along -Z).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetLoad {
    pub pattern: Id,
    pub q: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeLoad {
    pub node: Id,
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
    /// On a load pattern with several steps: the one step (1, 2, ...) this load belongs to; missing (0) = every
    /// step.
    #[serde(default, skip_serializing_if = "is_zero_u")]
    pub step: usize,
}

impl NodeLoad {
    pub fn as_array(&self) -> [f64; 6] {
        [self.fx, self.fy, self.fz, self.mx, self.my, self.mz]
    }
}

/// Load direction: global X/Y/Z or local 1/2/3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoadDir {
    X,
    Y,
    Z,
    #[serde(rename = "1")]
    L1,
    #[serde(rename = "2")]
    L2,
    #[serde(rename = "3")]
    L3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FrameLoad {
    /// Uniform load `w` (force per length of frame) from `from` to `to` (distances from end i;
    /// default: whole frame).
    Uniform {
        #[serde(alias = "element")]
        frame: Id,
        dir: LoadDir,
        w: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<f64>,
    },
    /// Load varying linearly from `w1` at `from` to `w2` at `to` (force per length; distances from end
    /// i, default: whole frame), one stretch of a trapezoidal load.
    Trapezoidal {
        #[serde(alias = "element")]
        frame: Id,
        dir: LoadDir,
        w1: f64,
        w2: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<f64>,
    },
    /// Point force `p` at distance `at` from end i.
    Point {
        #[serde(alias = "element")]
        frame: Id,
        dir: LoadDir,
        p: f64,
        at: f64,
    },
}

impl FrameLoad {
    pub fn frame(&self) -> &Id {
        match self {
            FrameLoad::Uniform { frame, .. }
            | FrameLoad::Trapezoidal { frame, .. }
            | FrameLoad::Point { frame, .. } => frame,
        }
    }

    /// The part of a distributed load on the stretch `s..e` of its frame (length `len`), as a load on
    /// the frame piece `piece` that starts at `s`. None for point loads and where less than `tol` is
    /// left.
    pub fn cut(&self, piece: &Id, len: f64, s: f64, e: f64, tol: f64) -> Option<FrameLoad> {
        let (from, to) = match self {
            FrameLoad::Uniform { from, to, .. } | FrameLoad::Trapezoidal { from, to, .. } => {
                (from.unwrap_or(0.0), to.unwrap_or(len))
            }
            FrameLoad::Point { .. } => return None,
        };
        let (a, b) = (from.max(s), to.min(e));
        if b - a <= tol {
            return None;
        }
        let full = a - s <= tol && e - b <= tol;
        let (from_p, to_p) = ((!full).then_some(a - s), (!full).then_some(b - s));
        Some(match self {
            FrameLoad::Uniform { dir, w, .. } => FrameLoad::Uniform {
                frame: piece.clone(),
                dir: *dir,
                w: *w,
                from: from_p,
                to: to_p,
            },
            FrameLoad::Trapezoidal { dir, w1, w2, .. } => {
                let at = |x: f64| w1 + (w2 - w1) * (x - from) / (to - from);
                FrameLoad::Trapezoidal {
                    frame: piece.clone(),
                    dir: *dir,
                    w1: at(a),
                    w2: at(b),
                    from: from_p,
                    to: to_p,
                }
            }
            FrameLoad::Point { .. } => unreachable!(),
        })
    }
}
