//! Bit-exact binary codecs for direct-history restart state: [`CaseResults`] (templates and
//! snapshots), [`RunningEnvelope`], [`FactorReasons`], [`FactorRecord`], and linear / nonlinear
//! stepper state.

use std::collections::BTreeMap;

use crate::cases::state::{committed, Names};
use crate::constraints::diaphragm::{DiaphragmAcceleration, DiaphragmMotion};
use crate::elements::frame::Hinges;
use crate::elements::LocalLoad;
use crate::model::cases::ComboType;
use crate::model::Id;
use crate::nonlinear::{Attempt, FactorReason, FactorReasons, FactorRecord};
use crate::numerics::sparse::Mended;
use crate::results::{
    CaseResults, ComponentValues, CrackedBeam, CrackedFactors, Disp, ElementResults, Equilibrium,
    FiberExtreme, FiberWallValues, Force, JointDrift, LateralLoad, LinkDeformation, NodeValues,
    PDeltaShape, PierForce, Saved, ShellCorner, ShellResults, SoilPressure, SpandrelForce, Station,
    Step, StoryDrift, StoryForce, WindResponse,
};
use crate::structure::frame_el::Elem;
use crate::structure::laws::{Laws, Set};
use crate::Error;

use super::{
    Evaluations, LineSearchCounts, LinearDirect, LinearState, NonlinearDirect, NonlinearState,
    RunningEnvelope, SampleRecorder,
};

/// Solver-side mirror of a direct history's restart state (R1-b).
/// All floating-point values travel as `u64` IEEE-754 bit patterns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryRestart {
    pub time: u64,
    pub h: u64,
    pub next_h: u64,
    pub grid_interval: usize,
    pub substep_in_span: usize,
    pub interval_substeps: u32,
    pub counters: HistoryRestartCounters,
    pub u: Vec<u64>,
    pub v: Vec<u64>,
    pub a: Vec<u64>,
    pub previous_damping: Vec<u64>,
    /// Input, damping, inertia and restoring work.
    pub energy: [u64; 4],
    /// In component order, including empty slots for memoryless laws.
    pub components: Vec<HistoryRestartComponent>,
    pub envelope: HistoryRestartEnvelope,
    /// Monitor index, best magnitude, sample and the full snapshot.
    pub peaks: Vec<(usize, u64, usize, Vec<u8>)>,
    pub timed_snapshots: Vec<(usize, Vec<u8>)>,
    pub factor: Option<HistoryRestartFactor>,
    /// Solver-private binary state (factor record, factor reasons, stall/line-search/carry/K0/C4b state).
    pub extras: Vec<u8>,
    pub names: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryRestartCounters {
    pub substeps: usize,
    pub carried: usize,
    pub iterations: usize,
    pub halvings: usize,
    pub factorizations: usize,
    pub solves: usize,
    pub evaluations: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryRestartComponent {
    pub deformation: u64,
    pub force: u64,
    pub work: u64,
    pub kept_d: u64,
    pub free: u64,
    pub memory: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryRestartEnvelope {
    pub template: Vec<u8>,
    pub high: Vec<u64>,
    pub low: Vec<u64>,
    pub high_steps: Vec<usize>,
    pub low_steps: Vec<usize>,
    pub walls: Vec<u8>,
    pub components: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryRestartFactor {
    pub h: u64,
    pub branches: Vec<u32>,
    pub slopes: Vec<u64>,
    pub kept_state: Vec<u8>,
}

struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn new(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
        }
    }

    fn u8(&mut self, v: u8) {
        self.out.push(v);
    }

    fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }

    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }

    fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }

    fn f64s<const N: usize>(&mut self, arr: &[f64; N]) {
        for &v in arr {
            self.f64(v);
        }
    }

    fn str(&mut self, s: &str) {
        self.usize(s.len());
        self.out.extend_from_slice(s.as_bytes());
    }

    fn id(&mut self, id: &Id) {
        self.str(&id.0);
    }

    fn vec<T>(&mut self, slice: &[T], mut f: impl FnMut(&mut Self, &T)) {
        self.usize(slice.len());
        for item in slice {
            f(self, item);
        }
    }

    fn opt<T>(&mut self, opt: Option<&T>, f: impl FnOnce(&mut Self, &T)) {
        match opt {
            Some(v) => {
                self.bool(true);
                f(self, v);
            }
            None => self.bool(false),
        }
    }
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    fn finish(self) -> Result<(), String> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err("trailing bytes in restart codec".into())
        }
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.rest.len() < n {
            return Err("truncated restart payload".into());
        }
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.bytes(1)?[0])
    }

    fn bool(&mut self) -> Result<bool, String> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(format!("invalid bool tag {other}")),
        }
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }

    fn usize(&mut self) -> Result<usize, String> {
        usize::try_from(self.u64()?).map_err(|_| "usize overflow in restart payload".into())
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(self.u64()?))
    }

    fn f64s<const N: usize>(&mut self) -> Result<[f64; N], String> {
        let mut out = [0.0; N];
        for slot in &mut out {
            *slot = self.f64()?;
        }
        Ok(out)
    }

    fn string(&mut self) -> Result<String, String> {
        let n = self.usize()?;
        let b = self.bytes(n)?;
        String::from_utf8(b.to_vec()).map_err(|e| format!("invalid utf8 in restart payload: {e}"))
    }

    fn id(&mut self) -> Result<Id, String> {
        Ok(Id(self.string()?))
    }

    fn vec<T>(
        &mut self,
        mut f: impl FnMut(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let n = self.usize()?;
        let mut out = Vec::with_capacity(n.min(4096));
        for _ in 0..n {
            out.push(f(self)?);
        }
        Ok(out)
    }

    fn opt<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        if self.bool()? {
            Ok(Some(f(self)?))
        } else {
            Ok(None)
        }
    }
}

fn write_hinges(w: &mut Writer, h: &Hinges) {
    w.bool(h.inside);
    for pair in &h.pieces {
        w.f64s(pair);
    }
    for row in &h.near {
        w.f64s(row);
    }
    for row in &h.jumps {
        w.f64s(row);
    }
    for row in &h.shape_jumps {
        w.f64s(row);
    }
    w.opt(h.shape_ends.as_ref(), |w, e| w.f64s(e));
}

fn read_hinges(r: &mut Reader<'_>) -> Result<Hinges, String> {
    Ok(Hinges {
        inside: r.bool()?,
        pieces: [r.f64s()?, r.f64s()?],
        near: [r.f64s()?, r.f64s()?],
        jumps: [r.f64s()?, r.f64s()?],
        shape_jumps: [r.f64s()?, r.f64s()?],
        shape_ends: r.opt(|r| r.f64s())?,
    })
}

fn write_local_load(w: &mut Writer, ld: &LocalLoad) {
    match *ld {
        LocalLoad::Point { dir, p, at } => {
            w.u8(0);
            w.usize(dir);
            w.f64(p);
            w.f64(at);
        }
        LocalLoad::Distributed {
            dir,
            w1,
            w2,
            from,
            to,
        } => {
            w.u8(1);
            w.usize(dir);
            w.f64(w1);
            w.f64(w2);
            w.f64(from);
            w.f64(to);
        }
    }
}

fn read_local_load(r: &mut Reader<'_>) -> Result<LocalLoad, String> {
    match r.u8()? {
        0 => Ok(LocalLoad::Point {
            dir: r.usize()?,
            p: r.f64()?,
            at: r.f64()?,
        }),
        1 => Ok(LocalLoad::Distributed {
            dir: r.usize()?,
            w1: r.f64()?,
            w2: r.f64()?,
            from: r.f64()?,
            to: r.f64()?,
        }),
        other => Err(format!("invalid local load tag {other}")),
    }
}

fn write_element(w: &mut Writer, el: &ElementResults) {
    w.id(&el.element);
    w.id(&el.nodes[0]);
    w.id(&el.nodes[1]);
    w.f64(el.length);
    w.f64s(&el.offsets);
    for row in &el.axes {
        w.f64s(row);
    }
    w.vec(&el.stations, |w, s| {
        w.f64(s.x);
        w.f64(s.P);
        w.f64(s.V2);
        w.f64(s.V3);
        w.f64(s.T);
        w.f64(s.M2);
        w.f64(s.M3);
        w.f64(s.ux);
        w.f64(s.uy);
        w.f64(s.uz);
    });
    w.f64s(&el.end_forces);
    w.vec(&el.loads, write_local_load);
    w.f64s(&el.end_displacements);
    write_hinges(w, &el.hinges);
    w.bool(el.enveloped);
    w.vec(&el.pieces, write_element);
    w.opt(el.pdelta.as_deref(), |w, pd| {
        w.f64s(&pd.ul);
        write_hinges(w, &pd.hinges);
        w.f64(pd.turn);
    });
}

fn read_element(
    r: &mut Reader<'_>,
    props: Option<&crate::elements::Props>,
) -> Result<ElementResults, String> {
    let element = r.id()?;
    let nodes = [r.id()?, r.id()?];
    let length = r.f64()?;
    let offsets = r.f64s()?;
    let axes = [r.f64s()?, r.f64s()?, r.f64s()?];
    let stations = r.vec(|r| {
        Ok(Station {
            x: r.f64()?,
            P: r.f64()?,
            V2: r.f64()?,
            V3: r.f64()?,
            T: r.f64()?,
            M2: r.f64()?,
            M3: r.f64()?,
            ux: r.f64()?,
            uy: r.f64()?,
            uz: r.f64()?,
        })
    })?;
    let end_forces = r.f64s()?;
    let loads = r.vec(read_local_load)?;
    let end_displacements = r.f64s()?;
    let hinges = read_hinges(r)?;
    let enveloped = r.bool()?;
    let pieces = r.vec(|r| read_element(r, None))?;
    let pdelta = r.opt(|r| {
        let ul = r.f64s()?;
        let hinges = read_hinges(r)?;
        let turn = r.f64()?;
        let props = props
            .ok_or_else(|| "missing frame properties for P-Delta snapshot restore".to_string())?
            .clone();
        Ok(Box::new(PDeltaShape {
            props,
            ul,
            hinges,
            turn,
        }))
    })?;
    Ok(ElementResults {
        element,
        nodes,
        length,
        offsets,
        axes,
        stations,
        end_forces,
        loads,
        end_displacements,
        hinges,
        enveloped,
        pieces,
        pdelta,
    })
}

fn write_component_values(w: &mut Writer, c: &ComponentValues) {
    w.id(&c.element);
    w.str(&c.direction);
    w.f64(c.deformation);
    w.f64(c.force);
    w.f64(c.plastic);
    w.f64(c.tangent);
    w.u32(c.branch);
    w.opt(c.steps.as_ref(), |w, s| {
        for &k in s {
            w.usize(k);
        }
    });
}

fn read_component_values(r: &mut Reader<'_>) -> Result<ComponentValues, String> {
    Ok(ComponentValues {
        element: r.id()?,
        direction: r.string()?,
        deformation: r.f64()?,
        force: r.f64()?,
        plastic: r.f64()?,
        tangent: r.f64()?,
        branch: r.u32()?,
        steps: r.opt(|r| Ok([r.usize()?, r.usize()?, r.usize()?, r.usize()?]))?,
    })
}

fn write_fiber_wall(w: &mut Writer, fw: &FiberWallValues) {
    w.id(&fw.element);
    w.f64(fw.axial);
    w.f64(fw.moment);
    w.f64(fw.concrete_compression);
    w.f64(fw.concrete_tension);
    w.f64(fw.steel_compression);
    w.f64(fw.steel_tension);
    w.opt(fw.steps.as_ref(), |w, s| {
        for &k in s {
            w.usize(k);
        }
    });
    w.opt(fw.governing.as_ref(), |w, g| {
        for slot in g {
            w.opt(slot.as_ref(), |w, ex| {
                w.usize(ex.fiber);
                w.f64(ex.position);
            });
        }
    });
    w.opt(fw.between_steps.as_ref(), |w, b| {
        for &flag in b {
            w.bool(flag);
        }
    });
}

fn read_fiber_wall(r: &mut Reader<'_>) -> Result<FiberWallValues, String> {
    Ok(FiberWallValues {
        element: r.id()?,
        axial: r.f64()?,
        moment: r.f64()?,
        concrete_compression: r.f64()?,
        concrete_tension: r.f64()?,
        steel_compression: r.f64()?,
        steel_tension: r.f64()?,
        steps: r.opt(|r| {
            Ok([
                r.usize()?,
                r.usize()?,
                r.usize()?,
                r.usize()?,
                r.usize()?,
                r.usize()?,
            ])
        })?,
        governing: r.opt(|r| {
            let mut out = [None; 4];
            for slot in &mut out {
                *slot = r.opt(|r| {
                    Ok(FiberExtreme {
                        fiber: r.usize()?,
                        position: r.f64()?,
                    })
                })?;
            }
            Ok(out)
        })?,
        between_steps: r.opt(|r| Ok([r.bool()?, r.bool()?, r.bool()?, r.bool()?]))?,
    })
}

pub(super) fn encode_case_results(c: &CaseResults) -> Vec<u8> {
    debug_assert!(c.history.is_none());
    let mut w = Writer::new(4096);
    w.id(&c.id);
    w.opt(c.combination.as_ref(), |w, ct| {
        w.u8(match ct {
            ComboType::LinearAdd => 0,
            ComboType::Envelope => 1,
            ComboType::Srss => 2,
            ComboType::Mean => 3,
        });
    });
    w.opt(c.step.as_ref(), |w, s| match *s {
        Step::Max => w.u8(0),
        Step::Min => w.u8(1),
        Step::Number(n) => {
            w.u8(2);
            w.usize(n);
        }
    });
    w.bool(c.spectrum);
    w.vec(&c.displacements, |w, nv| {
        w.id(&nv.node);
        w.f64s(&nv.values.as_array());
    });
    w.vec(&c.reactions, |w, nv| {
        w.id(&nv.node);
        w.f64s(&nv.values.as_array());
    });
    w.vec(&c.frames, write_element);
    w.vec(&c.links, write_element);
    w.vec(&c.link_deformations, |w, ld| {
        w.id(&ld.element);
        w.f64s(&ld.u);
    });
    w.vec(&c.soil_pressures, |w, sp| {
        w.id(&sp.element);
        w.id(&sp.node);
        w.f64(sp.pressure);
    });
    w.vec(&c.components, write_component_values);
    w.vec(&c.fiber_walls, write_fiber_wall);
    w.vec(&c.shells, |w, sh| {
        w.id(&sh.element);
        w.id(&sh.area);
        w.vec(&sh.nodes, |w, id| w.id(id));
        for row in &sh.axes {
            w.f64s(row);
        }
        w.vec(&sh.corners, |w, cn| {
            w.id(&cn.node);
            w.f64s(&cn.as_array());
        });
    });
    w.opt(c.equilibrium.as_ref(), |w, eq| {
        w.f64s(&eq.applied);
        w.f64s(&eq.reactions);
        w.f64(eq.relative_error);
        w.f64(eq.residual);
        w.f64(eq.error_beyond_roundoff);
        w.f64(eq.residual_beyond_roundoff);
        w.f64(eq.amplification);
        w.opt(eq.limit.as_ref(), |w, &l| w.f64(l));
    });
    w.opt(c.base_reaction.as_ref(), |w, br| w.f64s(br));
    w.vec(&c.joint_drifts, |w, jd| {
        w.str(&jd.story);
        w.id(&jd.node);
        w.id(&jd.below);
        w.f64s(&jd.drift);
    });
    w.vec(&c.story_drifts, |w, sd| {
        w.str(&sd.story);
        w.str(&sd.dir);
        w.f64(sd.drift);
        w.id(&sd.node);
    });
    w.vec(&c.story_forces, |w, sf| {
        w.str(&sf.story);
        w.f64s(&sf.top);
        w.f64s(&sf.bottom);
    });
    w.vec(&c.diaphragm_cm, |w, dm| {
        w.str(&dm.story);
        w.id(&dm.diaphragm);
        w.f64s(&dm.u);
        w.f64s(&dm.point);
        w.f64s(&dm.mass);
        w.id(&dm.joint);
    });
    w.vec(&c.diaphragm_accelerations, |w, da| {
        w.str(&da.story);
        w.id(&da.diaphragm);
        w.f64s(&da.max);
    });
    w.vec(&c.lateral_loads, |w, ll| {
        w.id(&ll.pattern);
        w.id(&ll.story);
        w.opt(ll.diaphragm.as_ref(), |w, d| w.id(d));
        w.f64(ll.fx);
        w.f64(ll.fy);
        w.f64(ll.mz);
        w.f64(ll.x);
        w.f64(ll.y);
    });
    w.vec(&c.wind_response, |w, wr| {
        w.id(&wr.pattern);
        w.id(&wr.story);
        w.f64(wr.along_disp);
        w.f64(wr.along_accel);
        w.opt(wr.across_disp.as_ref(), |w, &v| w.f64(v));
        w.opt(wr.across_accel.as_ref(), |w, &v| w.f64(v));
        w.opt(wr.rotation.as_ref(), |w, &v| w.f64(v));
        w.opt(wr.rotation_accel.as_ref(), |w, &v| w.f64(v));
    });
    w.vec(&c.pier_forces, |w, pf| {
        w.str(&pf.story);
        w.id(&pf.pier);
        w.f64s(&pf.top);
        w.f64s(&pf.bottom);
    });
    w.vec(&c.spandrel_forces, |w, sf| {
        w.str(&sf.story);
        w.id(&sf.spandrel);
        w.f64s(&sf.left);
        w.f64s(&sf.right);
    });
    w.vec(&c.cracked, |w, cf| {
        w.id(&cf.element);
        w.f64(cf.m11);
        w.f64(cf.m22);
    });
    w.vec(&c.cracked_beams, |w, cb| {
        w.id(&cb.element);
        w.f64(cb.i33);
    });
    w.opt(c.level.as_ref(), |w, &v| w.f64(v));
    w.bool(c.from_parts);
    w.opt(c.saved.as_ref(), |w, s| match *s {
        Saved::Step { snapshot } => {
            w.u8(0);
            w.bool(snapshot);
        }
        Saved::Bounds { count } => {
            w.u8(1);
            w.usize(count);
        }
        Saved::History => w.u8(2),
    });
    w.opt(c.stopped.as_ref(), |w, s| w.str(s));
    w.out
}

pub(super) fn decode_case_results(
    bytes: &[u8],
    frame_elems: &[Elem],
) -> Result<CaseResults, String> {
    let mut r = Reader::new(bytes);
    let id = r.id()?;
    let combination = r.opt(|r| match r.u8()? {
        0 => Ok(ComboType::LinearAdd),
        1 => Ok(ComboType::Envelope),
        2 => Ok(ComboType::Srss),
        3 => Ok(ComboType::Mean),
        other => Err(format!("invalid combo type tag {other}")),
    })?;
    let step = r.opt(|r| match r.u8()? {
        0 => Ok(Step::Max),
        1 => Ok(Step::Min),
        2 => Ok(Step::Number(r.usize()?)),
        other => Err(format!("invalid step tag {other}")),
    })?;
    let spectrum = r.bool()?;
    let displacements = r.vec(|r| {
        Ok(NodeValues {
            node: r.id()?,
            values: Disp::from(r.f64s()?),
        })
    })?;
    let reactions = r.vec(|r| {
        Ok(NodeValues {
            node: r.id()?,
            values: Force::from(r.f64s()?),
        })
    })?;
    let n_frames = r.usize()?;
    let mut frames = Vec::with_capacity(n_frames.min(4096));
    for i in 0..n_frames {
        let props = frame_elems.get(i).map(|e| &e.props);
        frames.push(read_element(&mut r, props)?);
    }
    let links = r.vec(|r| read_element(r, None))?;
    let link_deformations = r.vec(|r| {
        Ok(LinkDeformation {
            element: r.id()?,
            u: r.f64s()?,
        })
    })?;
    let soil_pressures = r.vec(|r| {
        Ok(SoilPressure {
            element: r.id()?,
            node: r.id()?,
            pressure: r.f64()?,
        })
    })?;
    let components = r.vec(read_component_values)?;
    let fiber_walls = r.vec(read_fiber_wall)?;
    let shells = r.vec(|r| {
        Ok(ShellResults {
            element: r.id()?,
            area: r.id()?,
            nodes: r.vec(|r| r.id())?,
            axes: [r.f64s()?, r.f64s()?, r.f64s()?],
            corners: r.vec(|r| Ok(ShellCorner::new(r.id()?, r.f64s()?)))?,
        })
    })?;
    let equilibrium = r.opt(|r| {
        Ok(Equilibrium {
            applied: r.f64s()?,
            reactions: r.f64s()?,
            relative_error: r.f64()?,
            residual: r.f64()?,
            error_beyond_roundoff: r.f64()?,
            residual_beyond_roundoff: r.f64()?,
            amplification: r.f64()?,
            limit: r.opt(|r| r.f64())?,
            scale: 0.0,
        })
    })?;
    let base_reaction = r.opt(|r| r.f64s())?;
    let joint_drifts = r.vec(|r| {
        Ok(JointDrift {
            story: r.string()?,
            node: r.id()?,
            below: r.id()?,
            drift: r.f64s()?,
        })
    })?;
    let story_drifts = r.vec(|r| {
        Ok(StoryDrift {
            story: r.string()?,
            dir: r.string()?,
            drift: r.f64()?,
            node: r.id()?,
        })
    })?;
    let story_forces = r.vec(|r| {
        Ok(StoryForce {
            story: r.string()?,
            top: r.f64s()?,
            bottom: r.f64s()?,
        })
    })?;
    let diaphragm_cm = r.vec(|r| {
        Ok(DiaphragmMotion {
            story: r.string()?,
            diaphragm: r.id()?,
            u: r.f64s()?,
            point: r.f64s()?,
            mass: r.f64s()?,
            joint: r.id()?,
        })
    })?;
    let diaphragm_accelerations = r.vec(|r| {
        Ok(DiaphragmAcceleration {
            story: r.string()?,
            diaphragm: r.id()?,
            max: r.f64s()?,
        })
    })?;
    let lateral_loads = r.vec(|r| {
        Ok(LateralLoad {
            pattern: r.id()?,
            story: r.id()?,
            diaphragm: r.opt(|r| r.id())?,
            fx: r.f64()?,
            fy: r.f64()?,
            mz: r.f64()?,
            x: r.f64()?,
            y: r.f64()?,
        })
    })?;
    let wind_response = r.vec(|r| {
        Ok(WindResponse {
            pattern: r.id()?,
            story: r.id()?,
            along_disp: r.f64()?,
            along_accel: r.f64()?,
            across_disp: r.opt(|r| r.f64())?,
            across_accel: r.opt(|r| r.f64())?,
            rotation: r.opt(|r| r.f64())?,
            rotation_accel: r.opt(|r| r.f64())?,
        })
    })?;
    let pier_forces = r.vec(|r| {
        Ok(PierForce {
            story: r.string()?,
            pier: r.id()?,
            top: r.f64s()?,
            bottom: r.f64s()?,
        })
    })?;
    let spandrel_forces = r.vec(|r| {
        Ok(SpandrelForce {
            story: r.string()?,
            spandrel: r.id()?,
            left: r.f64s()?,
            right: r.f64s()?,
        })
    })?;
    let cracked = r.vec(|r| {
        Ok(CrackedFactors {
            element: r.id()?,
            m11: r.f64()?,
            m22: r.f64()?,
        })
    })?;
    let cracked_beams = r.vec(|r| {
        Ok(CrackedBeam {
            element: r.id()?,
            i33: r.f64()?,
        })
    })?;
    let level = r.opt(|r| r.f64())?;
    let from_parts = r.bool()?;
    let saved = r.opt(|r| match r.u8()? {
        0 => Ok(Saved::Step {
            snapshot: r.bool()?,
        }),
        1 => Ok(Saved::Bounds { count: r.usize()? }),
        2 => Ok(Saved::History),
        other => Err(format!("invalid saved tag {other}")),
    })?;
    let stopped = r.opt(|r| r.string())?;
    r.finish()?;
    Ok(CaseResults {
        stage: None,
        id,
        combination,
        step,
        spectrum,
        displacements,
        reactions,
        frames,
        links,
        link_deformations,
        soil_pressures,
        components,
        fiber_walls,
        shells,
        equilibrium,
        base_reaction,
        joint_drifts,
        story_drifts,
        story_forces,
        diaphragm_cm,
        diaphragm_accelerations,
        lateral_loads,
        wind_response,
        pier_forces,
        spandrel_forces,
        cracked,
        cracked_beams,
        level,
        from_parts,
        saved,
        stopped,
        history: None,
    })
}

fn encode_envelope(env: &RunningEnvelope) -> HistoryRestartEnvelope {
    let template = env
        .template
        .as_ref()
        .map(encode_case_results)
        .unwrap_or_default();
    let mut walls = Writer::new(256);
    walls.vec(&env.wall_hi, write_fiber_wall);
    walls.vec(&env.wall_lo, write_fiber_wall);

    let mut comps = Writer::new(256);
    comps.vec(&env.comp_hi, write_component_values);
    comps.vec(&env.comp_lo, write_component_values);
    comps.vec(&env.comp_hi_steps, |w, s| {
        for &k in s {
            w.usize(k);
        }
    });
    comps.vec(&env.comp_lo_steps, |w, s| {
        for &k in s {
            w.usize(k);
        }
    });

    HistoryRestartEnvelope {
        template,
        high: env.hi.iter().map(|v| v.to_bits()).collect(),
        low: env.lo.iter().map(|v| v.to_bits()).collect(),
        high_steps: env.hi_step.clone(),
        low_steps: env.lo_step.clone(),
        walls: walls.out,
        components: comps.out,
    }
}

fn decode_envelope(
    env: &HistoryRestartEnvelope,
    frame_elems: &[Elem],
) -> Result<RunningEnvelope, String> {
    let template = if env.template.is_empty() {
        None
    } else {
        Some(decode_case_results(&env.template, frame_elems)?)
    };
    let mut rw = Reader::new(&env.walls);
    let wall_hi = rw.vec(read_fiber_wall)?;
    let wall_lo = rw.vec(read_fiber_wall)?;
    rw.finish()?;

    let mut rc = Reader::new(&env.components);
    let comp_hi = rc.vec(read_component_values)?;
    let comp_lo = rc.vec(read_component_values)?;
    let comp_hi_steps = rc.vec(|r| Ok([r.usize()?, r.usize()?, r.usize()?, r.usize()?]))?;
    let comp_lo_steps = rc.vec(|r| Ok([r.usize()?, r.usize()?, r.usize()?, r.usize()?]))?;
    rc.finish()?;

    Ok(RunningEnvelope {
        template,
        hi: env.high.iter().map(|&b| f64::from_bits(b)).collect(),
        lo: env.low.iter().map(|&b| f64::from_bits(b)).collect(),
        hi_step: env.high_steps.clone(),
        lo_step: env.low_steps.clone(),
        wall_hi,
        wall_lo,
        comp_hi,
        comp_lo,
        comp_hi_steps,
        comp_lo_steps,
    })
}

type EncodedPeaks = Vec<(usize, u64, usize, Vec<u8>)>;
type EncodedTimed = Vec<(usize, Vec<u8>)>;

fn encode_recorder_snapshots(recorder: &SampleRecorder) -> (EncodedPeaks, EncodedTimed) {
    let peaks = recorder
        .peak_best
        .iter()
        .enumerate()
        .filter_map(|(slot, (best, k, snap))| {
            snap.as_ref()
                .map(|s| (slot, best.to_bits(), *k, encode_case_results(s)))
        })
        .collect();
    let timed = recorder
        .time_snapshots
        .iter()
        .map(|(&k, snap)| (k, encode_case_results(snap)))
        .collect();
    (peaks, timed)
}

fn restore_recorder(
    recorder: &mut SampleRecorder,
    point: &HistoryRestart,
    frame_elems: &[Elem],
    saved_rows: usize,
) -> Result<(), String> {
    recorder.envelope = decode_envelope(&point.envelope, frame_elems)?;
    recorder.peak_best = vec![(-1.0, 0, None); recorder.peak_monitors.len()];
    for (slot, best_bits, k, bytes) in &point.peaks {
        if *slot >= recorder.peak_best.len() {
            return Err(format!("invalid peak monitor slot {slot} in restart state"));
        }
        let snap = decode_case_results(bytes, frame_elems)?;
        recorder.peak_best[*slot] = (f64::from_bits(*best_bits), *k, Some(snap));
    }
    recorder.time_snapshots = BTreeMap::new();
    for (k, bytes) in &point.timed_snapshots {
        recorder
            .time_snapshots
            .insert(*k, decode_case_results(bytes, frame_elems)?);
    }
    recorder.sample_at = saved_rows;
    Ok(())
}

fn write_reason(w: &mut Writer, r: FactorReason) {
    w.u8(match r {
        FactorReason::Start => 0,
        FactorReason::Size => 1,
        FactorReason::Branch => 2,
        FactorReason::Slopes => 3,
        FactorReason::Cost => 4,
    });
}

fn read_reason(r: &mut Reader<'_>) -> Result<FactorReason, String> {
    match r.u8()? {
        0 => Ok(FactorReason::Start),
        1 => Ok(FactorReason::Size),
        2 => Ok(FactorReason::Branch),
        3 => Ok(FactorReason::Slopes),
        4 => Ok(FactorReason::Cost),
        other => Err(format!("invalid factor reason tag {other}")),
    }
}

fn write_reasons(w: &mut Writer, reasons: &FactorReasons) {
    for r in FactorReason::ALL {
        w.usize(reasons.of(r));
    }
}

fn read_reasons(r: &mut Reader<'_>) -> Result<FactorReasons, String> {
    let mut out = FactorReasons::default();
    for reason in FactorReason::ALL {
        let count = r.usize()?;
        for _ in 0..count {
            out.add(reason);
        }
    }
    Ok(out)
}

fn write_factor_record(w: &mut Writer, rec: &FactorRecord) {
    w.usize(rec.factorizations);
    w.vec(&rec.failed, |w, &e| w.usize(e));
    w.usize(rec.with_negative);
    w.opt(rec.most_negative.as_ref(), |w, &(n, eq)| {
        w.usize(n);
        w.usize(eq);
    });
    w.vec(&rec.worst, |w, &(ratio, eq)| {
        w.f64(ratio);
        w.usize(eq);
    });
    w.vec(&rec.mended, |w, m| {
        w.usize(m.equation);
        w.f64(m.ratio);
    });
}

fn read_factor_record(r: &mut Reader<'_>) -> Result<FactorRecord, String> {
    Ok(FactorRecord {
        factorizations: r.usize()?,
        failed: r.vec(|r| r.usize())?,
        with_negative: r.usize()?,
        most_negative: r.opt(|r| Ok((r.usize()?, r.usize()?)))?,
        worst: r.vec(|r| Ok((r.f64()?, r.usize()?)))?,
        mended: r.vec(|r| {
            Ok(Mended {
                equation: r.usize()?,
                ratio: r.f64()?,
            })
        })?,
    })
}

fn bits_of(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn from_bits(v: &[u64]) -> Vec<f64> {
    v.iter().map(|&b| f64::from_bits(b)).collect()
}

/// Captures full linear direct-history state at a converged substep.
#[allow(clippy::too_many_arguments)]
pub(super) fn capture_linear(
    stepper: &LinearDirect,
    state: &LinearState,
    recorder: &SampleRecorder,
    time: f64,
    h: f64,
    grid_interval: usize,
    substep_in_span: usize,
    interval_substeps: u32,
) -> HistoryRestart {
    let (peaks, timed_snapshots) = encode_recorder_snapshots(recorder);
    let factor = stepper
        .cached_h
        .filter(|_| stepper.factor.is_some())
        .map(|ch| HistoryRestartFactor {
            h: ch.to_bits(),
            branches: Vec::new(),
            slopes: Vec::new(),
            kept_state: Vec::new(),
        });
    let mut extras = Writer::new(256);
    extras.u8(0); // linear tag
    extras.vec(&recorder.balance, |w, &(k, error, scale)| {
        w.usize(k);
        w.f64(error);
        w.f64(scale);
    });
    write_reasons(&mut extras, &stepper.reasons);
    write_factor_record(&mut extras, &stepper.record);
    extras.usize(stepper.factor_bytes);
    extras.usize(stepper.modal_bytes);
    extras.opt(stepper.cached_h.as_ref(), |w, &ch| w.f64(ch));

    HistoryRestart {
        time: time.to_bits(),
        h: h.to_bits(),
        next_h: h.to_bits(),
        grid_interval,
        substep_in_span,
        interval_substeps,
        counters: HistoryRestartCounters {
            substeps: stepper.substeps,
            carried: 0,
            iterations: 0,
            halvings: 0,
            factorizations: stepper.factorizations,
            solves: stepper.solves,
            evaluations: Vec::new(),
        },
        u: bits_of(&state.u),
        v: bits_of(&state.v),
        a: bits_of(&state.a),
        previous_damping: bits_of(&state.f_damp_prev),
        energy: [
            state.work_in.to_bits(),
            state.work_damp.to_bits(),
            state.work_inertia.to_bits(),
            state.work_restore.to_bits(),
        ],
        components: Vec::new(),
        envelope: encode_envelope(&recorder.envelope),
        peaks,
        timed_snapshots,
        factor,
        names: String::new(),
        extras: extras.out,
    }
}

/// Restores linear direct-history state, rebuilding the cached factor from its inputs without
/// counting the rebuild into the case's factorization statistics.
#[allow(clippy::too_many_arguments)]
pub(super) fn restore_linear(
    stepper: &mut LinearDirect,
    state: &mut LinearState,
    recorder: &mut SampleRecorder,
    point: &HistoryRestart,
    frame_elems: &[Elem],
    n_eq: usize,
    saved_rows: usize,
    what: &str,
) -> Result<(usize, usize, u32), Error> {
    let bad = |msg: String| Error::Invalid(format!("{what}: invalid restart state: {msg}"));
    if point.u.len() != n_eq
        || point.v.len() != n_eq
        || point.a.len() != n_eq
        || point.previous_damping.len() != n_eq
    {
        return Err(bad("kinematic vector length mismatch".into()));
    }
    let mut r = Reader::new(&point.extras);
    let tag = r.u8().map_err(bad)?;
    if tag != 0 {
        return Err(bad(format!("expected linear restart tag 0, got {tag}")));
    }
    recorder.balance = r
        .vec(|r| Ok((r.usize()?, r.f64()?, r.f64()?)))
        .map_err(bad)?;
    let reasons = read_reasons(&mut r).map_err(bad)?;
    let record = read_factor_record(&mut r).map_err(bad)?;
    let factor_bytes = r.usize().map_err(bad)?;
    let modal_bytes = r.usize().map_err(bad)?;
    let cached_h = r.opt(|r| r.f64()).map_err(bad)?;
    r.finish().map_err(bad)?;

    restore_recorder(recorder, point, frame_elems, saved_rows).map_err(bad)?;

    state.u = from_bits(&point.u);
    state.v = from_bits(&point.v);
    state.a = from_bits(&point.a);
    state.f_damp_prev = from_bits(&point.previous_damping);
    state.work_in = f64::from_bits(point.energy[0]);
    state.work_damp = f64::from_bits(point.energy[1]);
    state.work_inertia = f64::from_bits(point.energy[2]);
    state.work_restore = f64::from_bits(point.energy[3]);

    if let Some(f) = &point.factor {
        stepper.ensure_factor(f64::from_bits(f.h), what)?;
    } else {
        stepper.cached_h = cached_h;
    }
    stepper.substeps = point.counters.substeps;
    stepper.factorizations = point.counters.factorizations;
    stepper.solves = point.counters.solves;
    stepper.reasons = reasons;
    stepper.record = record;
    stepper.factor_bytes = factor_bytes;
    stepper.modal_bytes = modal_bytes;

    Ok((
        point.grid_interval,
        point.substep_in_span,
        point.interval_substeps,
    ))
}

/// Captures full nonlinear direct-history state at a converged (or C7-carried) substep.
#[allow(clippy::too_many_arguments)]
pub(super) fn capture_nonlinear(
    stepper: &NonlinearDirect<'_>,
    state: &NonlinearState,
    recorder: &SampleRecorder,
    time: f64,
    h: f64,
    next_h: f64,
    grid_interval: usize,
    substep_in_span: usize,
    interval_substeps: u32,
) -> HistoryRestart {
    let (peaks, timed_snapshots) = encode_recorder_snapshots(recorder);
    let ls = stepper.line_search_counts();
    let n_comp = state.comp_d.len();
    let components = (0..n_comp)
        .map(|i| HistoryRestartComponent {
            deformation: state.comp_d[i].to_bits(),
            force: state.comp_force[i].to_bits(),
            work: state.comp_work[i].to_bits(),
            ..committed(&state.kept, i)
        })
        .collect();

    let factor = stepper
        .cached_h
        .filter(|_| stepper.factor.is_some())
        .map(|ch| HistoryRestartFactor {
            h: ch.to_bits(),
            branches: stepper.cached_set.clone().unwrap_or_default(),
            slopes: bits_of(&stepper.cached_slopes),
            kept_state: Vec::new(),
        });

    let mut extras = Writer::new(512);
    extras.u8(4); // nonlinear tag
    let names = Names::new(stepper.structure, &BTreeMap::new());

    extras.usize(stepper.stalls);
    extras.usize(ls.most_in_iteration);
    extras.usize(ls.lists_cut);
    extras.usize(ls.longest_cut);
    extras.vec(&stepper.iteration_counts, |w, &c| w.usize(c));
    extras.usize(stepper.carried_in_a_row);
    extras.f64(stepper.largest_carried);
    extras.vec(&recorder.balance, |w, &(k, error, scale)| {
        w.usize(k);
        w.f64(error);
        w.f64(scale);
    });
    write_reasons(&mut extras, &stepper.reasons);
    write_factor_record(&mut extras, &stepper.record);
    extras.usize(stepper.factor_bytes);
    extras.usize(stepper.modal_bytes);
    extras.opt(stepper.failed_try.as_ref(), |w, &(fh, reason)| {
        w.f64(fh);
        write_reason(w, reason);
    });
    extras.vec(&stepper.committed_branches.0, |w, &b| w.u32(b));
    extras.vec(&stepper.committed_branches.1, |w, &s| w.f64(s));
    extras.f64(stepper.t_reached);
    extras.opt(stepper.cached_h.as_ref(), |w, &ch| w.f64(ch));
    extras.opt(stepper.cached_set.as_ref(), |w, set| {
        w.vec(set, |w, &b| w.u32(b));
    });
    extras.vec(&stepper.cached_slopes, |w, &s| w.f64(s));

    HistoryRestart {
        time: time.to_bits(),
        h: h.to_bits(),
        next_h: next_h.to_bits(),
        grid_interval,
        substep_in_span,
        interval_substeps,
        counters: HistoryRestartCounters {
            substeps: stepper.substeps,
            carried: stepper.carried,
            iterations: stepper.iterations,
            halvings: stepper.halvings,
            factorizations: stepper.factorizations,
            solves: stepper.solves,
            evaluations: vec![
                ls.evaluations.newton,
                ls.evaluations.kink,
                ls.evaluations.halving,
            ],
        },
        u: bits_of(&state.u),
        v: bits_of(&state.v),
        a: bits_of(&state.a),
        previous_damping: bits_of(&state.f_damp_prev),
        energy: [
            state.work_in.to_bits(),
            state.work_damp.to_bits(),
            state.work_inertia.to_bits(),
            state.work_restore.to_bits(),
        ],
        components,
        envelope: encode_envelope(&recorder.envelope),
        peaks,
        timed_snapshots,
        factor,
        names: serde_json::to_string(&names).expect("joint and component names"),
        extras: extras.out,
    }
}

/// Resumed nonlinear cursor returned by [`restore_nonlinear`].
pub(super) struct NonlinearResume {
    pub(super) grid_interval: usize,
    /// When `substep_in_span > 0`, mid-span resume at `(time, accepted)`.
    pub(super) mid_span: Option<(f64, u32)>,
    pub(super) interval_substeps: u32,
    pub(super) h_cur: f64,
}

/// Restores nonlinear direct-history state, rebuilding any cached factor via `make_factor`
/// without altering counters, reasons, or `FactorRecord`.
#[allow(clippy::too_many_arguments)]
pub(super) fn restore_nonlinear(
    stepper: &mut NonlinearDirect<'_>,
    state: &mut NonlinearState,
    recorder: &mut SampleRecorder,
    point: &HistoryRestart,
    laws: Option<&Laws>,
    frame_elems: &[Elem],
    n_eq: usize,
    saved_rows: usize,
    what: &str,
) -> Result<NonlinearResume, Error> {
    let bad = |msg: String| Error::Invalid(format!("{what}: invalid restart state: {msg}"));
    if point.u.len() != n_eq
        || point.v.len() != n_eq
        || point.a.len() != n_eq
        || point.previous_damping.len() != n_eq
    {
        return Err(bad("kinematic vector length mismatch".into()));
    }
    let n_comp = laws.map_or(0, |l| l.components.len());
    if point.components.len() != n_comp {
        return Err(bad("component count mismatch".into()));
    }
    if point.counters.evaluations.len() != 3 {
        return Err(bad("evaluation counter length mismatch".into()));
    }

    let mut r = Reader::new(&point.extras);
    let tag = r.u8().map_err(bad)?;
    if tag != 4 {
        return Err(bad(format!("expected nonlinear restart tag 4, got {tag}")));
    }
    let names: Names = serde_json::from_str(&point.names).map_err(|e| bad(e.to_string()))?;
    let target = Names::new(stepper.structure, &BTreeMap::new());
    let restored = names.read(&target, point, stepper.structure).map_err(bad)?;
    // A mid-case restart also carries numbered snapshots and factor data.
    if restored.equations.iter().copied().ne(0..n_eq)
        || restored.components.iter().copied().ne(0..n_comp)
    {
        return Err(bad("numbering changed during a history".into()));
    }
    let stalls = r.usize().map_err(bad)?;
    let most_in_iteration = r.usize().map_err(bad)?;
    let lists_cut = r.usize().map_err(bad)?;
    let longest_cut = r.usize().map_err(bad)?;
    let iteration_counts = r.vec(|r| r.usize()).map_err(bad)?;
    let carried_in_a_row = r.usize().map_err(bad)?;
    let largest_carried = r.f64().map_err(bad)?;
    recorder.balance = r
        .vec(|r| Ok((r.usize()?, r.f64()?, r.f64()?)))
        .map_err(bad)?;
    let reasons = read_reasons(&mut r).map_err(bad)?;
    let record = read_factor_record(&mut r).map_err(bad)?;
    let factor_bytes = r.usize().map_err(bad)?;
    let modal_bytes = r.usize().map_err(bad)?;
    let failed_try = r.opt(|r| Ok((r.f64()?, read_reason(r)?))).map_err(bad)?;
    let committed_set: Set = r.vec(|r| r.u32()).map_err(bad)?;
    let committed_slopes = r.vec(|r| r.f64()).map_err(bad)?;
    let t_reached = r.f64().map_err(bad)?;
    let cached_h = r.opt(|r| r.f64()).map_err(bad)?;
    let cached_set = r.opt(|r| r.vec(|r| r.u32())).map_err(bad)?;
    let cached_slopes = r.vec(|r| r.f64()).map_err(bad)?;
    r.finish().map_err(bad)?;

    restore_recorder(recorder, point, frame_elems, saved_rows).map_err(bad)?;

    state.u = restored.u;
    state.v = restored.v;
    state.a = restored.a;
    state.f_damp_prev = from_bits(&point.previous_damping);
    state.work_in = f64::from_bits(point.energy[0]);
    state.work_damp = f64::from_bits(point.energy[1]);
    state.work_inertia = f64::from_bits(point.energy[2]);
    state.work_restore = f64::from_bits(point.energy[3]);

    state.comp_d = Vec::with_capacity(n_comp);
    state.comp_force = Vec::with_capacity(n_comp);
    state.comp_work = Vec::with_capacity(n_comp);
    state.kept = restored.kept;
    for c in &point.components {
        state.comp_d.push(f64::from_bits(c.deformation));
        state.comp_force.push(f64::from_bits(c.force));
        state.comp_work.push(f64::from_bits(c.work));
    }

    if let Some(f) = &point.factor {
        let slopes = from_bits(&f.slopes);
        match stepper.make_factor(
            f64::from_bits(f.h),
            &f.branches,
            &slopes,
            FactorReason::Start,
        )? {
            Ok(()) => {}
            Err(why) => {
                return Err(Error::Invalid(format!(
                    "{what}: failed to rebuild cached factor on resume: {why}"
                )));
            }
        }
    } else {
        stepper.cached_h = cached_h;
        stepper.cached_set = cached_set;
        stepper.cached_slopes = cached_slopes;
    }

    stepper.substeps = point.counters.substeps;
    stepper.carried = point.counters.carried;
    stepper.iterations = point.counters.iterations;
    stepper.halvings = point.counters.halvings;
    stepper.factorizations = point.counters.factorizations;
    stepper.solves = point.counters.solves;
    stepper.stalls = stalls;
    stepper.line_search.set(LineSearchCounts {
        evaluations: Evaluations {
            newton: point.counters.evaluations[0],
            kink: point.counters.evaluations[1],
            halving: point.counters.evaluations[2],
        },
        most_in_iteration,
        lists_cut,
        longest_cut,
    });
    stepper.iteration_counts = iteration_counts;
    stepper.carried_in_a_row = carried_in_a_row;
    stepper.largest_carried = largest_carried;
    stepper.reasons = reasons;
    stepper.record = record;
    stepper.factor_bytes = factor_bytes;
    stepper.modal_bytes = modal_bytes;
    stepper.attempt = Attempt::default();
    stepper.failed_try = failed_try;
    stepper.committed_branches = (committed_set, committed_slopes);
    stepper.t_reached = t_reached;

    let mid_span = (point.substep_in_span > 0)
        .then(|| (f64::from_bits(point.time), point.substep_in_span as u32));

    Ok(NonlinearResume {
        grid_interval: point.grid_interval,
        mid_span,
        interval_substeps: point.interval_substeps,
        h_cur: f64::from_bits(point.next_h),
    })
}
