//! The event clock belongs to the case. Only a member's accumulated free
//! deformation, load curve and stiffness are needed in the view used by recovery.
use super::laws::{concrete_share, Law};
use crate::elements::LocalLoad;
use crate::loads::Loaded;
use crate::model::Model;
use crate::model::{FrameKind, Id, Stage, StageParts};
use crate::numerics::resources::Resources;
use crate::structure::{
    blocks::Block,
    frame_el::Elem,
    shell_el::ShellEl,
    stage::{FreeCurve, StageBase, StageView},
    Structure,
};
use crate::{arms, axes};
use std::collections::{HashMap, HashSet};

pub(crate) fn ends(
    days: f64,
    n: usize,
    grid: Option<&str>,
    active: bool,
) -> impl ExactSizeIterator<Item = f64> {
    let equal = grid == Some("equal");
    let count = if days == 0. {
        0
    } else if equal && !active && n > 1 {
        n - 1
    } else {
        n
    };
    (0..count).map(move |i| {
        let k = i + 1;
        if k == count {
            days
        } else if !equal {
            days * (k as f64 / n as f64).powi(3)
        } else if active {
            days * k as f64 / n as f64
        } else {
            let first = days / n as f64;
            first + (days - first) * (k - 1) as f64 / (n - 2) as f64
        }
    })
}

#[derive(Clone)]
struct Class {
    law: Law,
    offset: f64,
    first: usize,
    phi: Vec<f64>,
    delta: Vec<f64>,
}
impl Class {
    fn advance(&mut self, events: &[f64], start: f64, day: f64) {
        if self.law.time.creep != Some(true) {
            return;
        }
        self.delta.clear();
        // A just-recorded redistribution is already half a step old.
        for t in &events[self.first + self.phi.len()..] {
            self.phi
                .push(self.law.phi(start + self.offset, *t + self.offset));
        }
        for (old, &t) in self.phi.iter_mut().zip(&events[self.first..]) {
            let p = self.law.phi(day + self.offset, t + self.offset);
            self.delta.push(p - *old);
            *old = p;
        }
    }
}

#[derive(Clone)]
struct Creep {
    first: usize,
    last: Vec<f64>,
    weights: Vec<f64>,
}

/// Loads arriving together have the same age, even through later redistribution.
#[derive(Clone)]
struct Applied {
    event: usize,
    loads: Vec<LocalLoad>,
    fixed: [f64; 12],
    axial: f64,
    transverse: f64,
}

impl Applied {
    fn add_curve(&self, ratio: f64, curve: &mut FreeCurve) {
        let factor = |dir: usize| {
            ratio
                * if dir == 0 {
                    self.axial
                } else {
                    self.transverse
                }
        };
        for (i, f) in self.fixed.iter().enumerate() {
            curve.fixed[i] += factor(i % 6) * f;
        }
        for mut load in self.loads.iter().copied() {
            match &mut load {
                LocalLoad::Point { dir, p, .. } => *p *= factor(*dir),
                LocalLoad::Distributed { dir, w1, w2, .. } => {
                    *w1 *= factor(*dir);
                    *w2 *= factor(*dir);
                }
            }
            curve.loads.push(load)
        }
    }
}

#[derive(Clone)]
struct Member {
    first: usize,
    applied: Vec<Applied>,
    class: usize,
    ratio: f64,
    factored: f64,
    e28: f64,
    area: f64,
    bars: f64,
    steel: f64,
    creep: Option<Creep>,
}

#[derive(Clone)]
pub(crate) struct History {
    end_forces: bool,
    resources: Resources,
    pub report: Report,
    events: Vec<f64>,
    classes: Vec<Class>,
    keys: HashMap<(Id, u64, u64), usize>,
    members: Vec<Option<Member>>,
    walls: Vec<Wall>,
    ages: HashMap<usize, f64>,
    references: HashMap<usize, (Reference, Block)>,
    changed: HashMap<usize, (Elem, Block)>,
}

impl History {
    pub fn new(count: usize, resources: Resources, end_forces: bool) -> Self {
        Self {
            end_forces,
            resources,
            report: Report::default(),
            events: vec![],
            classes: vec![],
            keys: HashMap::new(),
            members: (0..count).map(|_| None).collect(),
            walls: vec![],
            ages: HashMap::new(),
            references: HashMap::new(),
            changed: HashMap::new(),
        }
    }

    /// Only a timed successor copies the event arrays. Start a new case report.
    pub(crate) fn resume(&self, model: &Model) -> Self {
        let mut h = self.clone();
        h.report = Report::default();
        if self.end_forces {
            for (m, f) in h.members.iter().zip(&model.frames) {
                if m.as_ref().is_some_and(|m| m.creep.is_some()) {
                    h.report
                        .ends
                        .insert(f.object.as_ref().unwrap_or(&f.id).clone());
                }
            }
        }
        h
    }
    fn class(&mut self, mat: &crate::model::Material, h: f64, offset: f64, stress: f64) -> usize {
        let time = mat.time.as_ref().unwrap();
        let key = (mat.id.clone(), h.to_bits(), offset.to_bits());
        let class = *self.keys.entry(key).or_insert_with(|| {
            let i = self.classes.len();
            self.classes.push(Class {
                law: Law {
                    time: time.clone(),
                    h,
                    f: mat.fc.unwrap_or(0.) * stress / 1e6 + 8.,
                },
                offset,
                first: self.events.len(),
                phi: vec![],
                delta: vec![],
            });
            i
        });
        class
    }
    fn enter_walls(
        &mut self,
        s: &Structure<'_>,
        base: StageBase<'_>,
        v: &mut StageView,
        stage: &Stage,
        parts: &StageParts,
        day: f64,
    ) {
        let m = s.model;
        let length = m.units.metres();
        let stress = m.units.newtons() / length.powi(2);
        let mut reset = HashSet::new();
        let mut young = HashSet::new();
        for (list, age) in parts.add.iter().zip(&stage.add) {
            for id in &list.areas {
                let ai = s.area_index[id];
                self.ages.insert(ai, age.age - day);
                reset.insert(ai);
                if age.age == 0. {
                    young.insert(ai);
                }
            }
        }
        let changed: HashSet<_> = parts
            .change
            .iter()
            .flat_map(|l| l.areas.iter().map(|id| s.area_index[id]))
            .collect();
        reset.extend(&changed);
        let mut old: HashMap<_, _> = self.walls.drain(..).map(|w| (w.b, w)).collect();
        let panels = base
            .shells
            .iter()
            .enumerate()
            .map(|(i, e)| (e.area, v.shell_block_index(i), Kind::Panel(i)));
        let simple = base
            .simplified_walls
            .iter()
            .enumerate()
            .map(|(i, e)| (e.area, v.swall_block_index(i), Kind::Simple(i)));
        let edges = s.edge_ties.iter().enumerate().map(|(i, _)| {
            (
                s.area_index[&m.edge_constraints[i].area],
                v.edge_block_index(i),
                Kind::Edge(i),
            )
        });
        let corners = s
            .wall_joints
            .iter()
            .enumerate()
            .map(|(i, e)| (e.area, v.wall_block_index(i), Kind::Corner(i)));
        let blocks: Vec<_> = panels.chain(simple).chain(edges).chain(corners).collect();
        let mut hosts = HashMap::new();
        for (ai, b, kind) in blocks {
            let a = &m.areas[ai];
            if changed.contains(&ai) {
                let r = match kind {
                    Kind::Panel(i) => Reference::Panel(Box::new(v.shells(base)[i].clone())),
                    Kind::Simple(i) => {
                        Reference::Simple(Box::new(v.simplified_walls(base)[i].clone()))
                    }
                    Kind::Edge(i) => Reference::Spring(v.edge_ties(s)[i].k.clone()),
                    Kind::Corner(i) => Reference::Spring(v.wall_joints(s)[i].k.clone()),
                };
                self.references.insert(b, (r, v.changed_blocks[&b].clone()));
            }
            if v.parts[b].is_none() {
                continue;
            }
            if !reset.contains(&ai) {
                if let Some(w) = old.remove(&b) {
                    hosts.insert(ai, w.class);
                    self.walls.push(w);
                    continue;
                }
            }
            let sec = m
                .area_section(v.changed_area_sections.get(&ai).unwrap_or(&a.section))
                .unwrap();
            let (mid, thickness) = sec.analysed();
            let mat = m.material(mid).unwrap();
            let Some(time) = mat.time.as_ref().filter(|t| t.active()) else {
                continue;
            };
            let offset = self.ages[&ai];
            let class = if matches!(kind, Kind::Panel(_) | Kind::Simple(_)) {
                if !s.timed_wall(ai) {
                    continue;
                }
                let h = thickness * length * 1000.;
                let class = self.class(mat, h, offset, stress);
                hosts.insert(ai, class);
                if young.contains(&ai) && time.creep == Some(true) {
                    let object = a.object.as_ref().unwrap_or(&a.id);
                    self.report.young_walls.insert(object.clone());
                }
                class
            } else {
                let Some(&class) = hosts.get(&ai) else {
                    continue;
                };
                class
            };
            let ratio = self.classes[class].law.modulus(day + offset);
            let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
            let (nodes, axes, arms) = match kind {
                Kind::Panel(i) => {
                    let el = &base.shells[i];
                    (el.nodes.clone(), el.shell.axes, el.arm.clone())
                }
                Kind::Simple(i) => {
                    let el = &base.simplified_walls[i];
                    (el.nodes.to_vec(), el.wall.edge_axes, el.arm.clone())
                }
                Kind::Edge(i) => (s.edge_ties[i].nodes.to_vec(), identity, None),
                Kind::Corner(i) => (s.wall_joints[i].nodes.to_vec(), identity, None),
            };
            let pt = |i: usize| {
                axes::add(
                    crate::model::coords(&m.nodes[nodes[i]]),
                    arms.as_ref().map_or([0.; 3], |a| a[i]),
                )
            };
            let points = (0..nodes.len())
                .map(|i| axes::to_local(&axes, axes::sub(pt(i), pt(0))))
                .collect();
            let bars = if matches!(kind, Kind::Panel(_) | Kind::Simple(_)) && time.drying() {
                let r = a.creep_reinforcement.as_ref();
                let q = sec.creep_reinforcement.as_ref();
                let vertical = r
                    .and_then(|x| x.vertical)
                    .or_else(|| q.and_then(|x| x.vertical));
                let horizontal = r
                    .and_then(|x| x.horizontal)
                    .or_else(|| q.and_then(|x| x.horizontal));
                if vertical.is_none() || horizontal.is_none() {
                    self.report
                        .wall_bars
                        .add(a.object.as_ref().unwrap_or(&a.id), &sec.id)
                }
                let steel = r
                    .and_then(|x| x.e)
                    .or_else(|| q.and_then(|x| x.e))
                    .unwrap_or(199_947_978.795_957_62 * 1000. / stress);
                Some(Bars {
                    nu: if matches!(kind, Kind::Simple(_))
                        || m.wall_poisson == crate::model::WallPoisson::Off
                    {
                        0.
                    } else {
                        mat.poisson()
                    },
                    vertical: vertical.unwrap_or(0.0025) * steel / mat.e,
                    horizontal: horizontal.unwrap_or(0.0025) * steel / mat.e,
                })
            } else {
                None
            };
            let width = 6 * (nodes.len() - 1);
            let w = Wall {
                b,
                kind,
                nodes,
                points,
                axes,
                arms,
                bars,
                class,
                ratio,
                factored: ratio,
                creep: (time.creep == Some(true)).then(|| Creep {
                    first: self.events.len(),
                    last: vec![0.; width],
                    weights: vec![],
                }),
            };
            if time.aging == Some(true) {
                w.scale(s, base, v, self.references.get(&b))
            }
            self.walls.push(w)
        }
    }

    /// Reset memory on replacement. A section change retains the age of the concrete.
    pub fn enter(
        &mut self,
        s: &Structure<'_>,
        base: StageBase<'_>,
        v: &mut StageView,
        stage: &Stage,
        parts: &StageParts,
        day: f64,
    ) {
        let m = s.model;
        for list in &parts.remove {
            for id in &list.frames {
                self.members[s.element_index[id]] = None
            }
        }
        for (list, age) in parts
            .add
            .iter()
            .zip(&stage.add)
            .map(|(p, a)| (p, Some(a.age)))
            .chain(parts.change.iter().map(|p| (p, None)))
        {
            for id in &list.frames {
                let b = s.element_index[id];
                let f = &m.frames[b];
                let mat = m.material(&f.material).unwrap();
                let Some(time) = mat.time.as_ref().filter(|t| t.active()) else {
                    continue;
                };
                let sec = m.section(v.frame_section(b).unwrap_or(&f.section)).unwrap();
                let offset = if let Some(age) = age {
                    age - day
                } else {
                    if time.aging == Some(true) {
                        self.changed.insert(
                            b,
                            (v.frames(base)[b].clone(), v.frame_block(b, base).clone()),
                        );
                    }
                    self.classes[self.members[b].as_ref().unwrap().class].offset
                };
                let length = m.units.metres();
                let stress = m.units.newtons() / length.powi(2);
                let h = sec.notional().unwrap_or(1.) * length * 1000.;
                let class = self.class(mat, h, offset, stress);
                let ratio = self.classes[class].law.modulus(day + offset);
                if time.aging == Some(true) {
                    v.scale_frame(b, base, self.changed.get(&b), ratio)
                }
                let r = sec.reinforcement.as_ref();
                let beam = m.is_beam(f);
                let object = f.object.as_ref().unwrap_or(id);
                if self.end_forces && time.creep == Some(true) {
                    self.report.ends.insert(object.clone());
                }
                if time.drying() {
                    let area = r.and_then(|r| r.area);
                    if beam && area.is_some_and(|a| a > 0.) {
                        self.report.beams.add(object, &sec.id)
                    }
                    if !beam && area.is_none() {
                        self.report.assumed.add(object, &sec.id)
                    }
                }
                if age == Some(0.) && time.creep == Some(true) {
                    self.report.young.insert(object.clone());
                }
                let bars = if beam {
                    0.
                } else {
                    r.and_then(|r| r.area).unwrap_or(0.01 * sec.A)
                };
                let steel = r
                    .and_then(|r| r.e)
                    .unwrap_or(199_947_978.795_957_62 * 1000. / stress);
                let width = if f.kind == FrameKind::Truss { 1 } else { 6 };
                self.members[b] = Some(Member {
                    first: self.events.len(),
                    applied: vec![],
                    class,
                    ratio,
                    factored: ratio,
                    e28: mat.e,
                    area: sec.A,
                    bars,
                    steel,
                    creep: (time.creep == Some(true)).then(|| Creep {
                        first: self.events.len(),
                        last: vec![0.; width],
                        weights: vec![],
                    }),
                });
            }
        }
        self.enter_walls(s, base, v, stage, parts, day);
        self.factored();
    }
    /// Room for the events of a stage at once: a list that doubles as it grows would take up to twice the memory
    /// that the plan counts.
    pub fn reserve(&mut self, events: usize) {
        for c in self
            .members
            .iter_mut()
            .flatten()
            .filter_map(|m| m.creep.as_mut())
            .chain(self.walls.iter_mut().filter_map(|w| w.creep.as_mut()))
        {
            c.weights.reserve_exact(events * c.last.len())
        }
    }

    /// Use all retained loads at a section change, otherwise only this stage's additions.
    pub fn apply(&mut self, total: &Loaded, added: Option<&Loaded>) {
        let event = self.events.len();
        for (b, m) in self.members.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let Some(l) = (if m.first == event { Some(total) } else { added }) else {
                continue;
            };
            if !l.elem_loads[b].is_empty()
                && (m.creep.is_some() || self.classes[m.class].law.time.aging == Some(true))
            {
                m.applied.push(Applied {
                    event,
                    loads: l.elem_loads[b].clone(),
                    fixed: l.fixed[b],
                    axial: 0.,
                    transverse: 0.,
                })
            }
        }
    }

    pub fn present(&self) -> bool {
        !self.walls.is_empty() || self.members.iter().any(Option::is_some)
    }
    pub fn factored(&mut self) {
        for w in &mut self.walls {
            w.factored = w.ratio
        }
        for m in self.members.iter_mut().flatten() {
            m.factored = m.ratio
        }
    }

    /// The change of elastic deformation, expressed at E28, counts from the event's day.
    pub fn record(
        &mut self,
        base: StageBase<'_>,
        v: &StageView,
        u: &[f64],
        day: f64,
        loads: &Loaded,
    ) {
        self.events.push(day);
        for w in &mut self.walls {
            if w.creep.is_none() {
                continue;
            }
            let d = w.elastic(base, v, u);
            let c = w.creep.as_mut().unwrap();
            for (last, x) in c.last.iter_mut().zip(&d[6..]) {
                let now = x * w.ratio;
                c.weights.push(now - *last);
                *last = now;
            }
        }
        for (b, m) in self.members.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let Some(c) = &mut m.creep else { continue };
            let el = &v.frames(base)[b];
            let ug = v
                .element_u(b, &el.nodes, base.block(b), u)
                .try_into()
                .unwrap();
            let d = if self.end_forces {
                el.end_deformations(ug, &loads.fixed[b], &loads.elem_loads[b])
            } else {
                el.deformations(ug)
            };
            for (last, x) in c.last.iter_mut().zip(d) {
                let now = x * m.ratio;
                c.weights.push(now - *last);
                *last = now;
            }
        }
    }

    /// Advance without stress, then let equilibrium redistribute the forces.
    /// Return whether the stage factor needs replacing and the force norm on free equations.
    pub fn advance(
        &mut self,
        s: &Structure,
        base: StageBase<'_>,
        v: &mut StageView,
        u: &[f64],
        day: f64,
        end: f64,
    ) -> (bool, f64) {
        for c in &mut self.classes {
            c.advance(&self.events, day, end)
        }
        // Each member's own sum over its events: the same on any number of threads.
        let classes = &self.classes;
        let crept: Vec<[f64; 6]> = self.resources.map(&self.members, |m| {
            let mut d = [0.; 6];
            if let Some((m, c)) = m.as_ref().and_then(|m| Some((m, m.creep.as_ref()?))) {
                let class = &classes[m.class];
                let deltas = &class.delta[c.first - class.first..];
                for (&dp, w) in deltas.iter().zip(c.weights.chunks_exact(c.last.len())) {
                    for (x, y) in d.iter_mut().zip(w) {
                        *x += dp * y
                    }
                }
            }
            d
        });
        let mut rebuild = false;
        let mut rhs = vec![0.; s.map.n_eq];
        for (b, m) in self.members.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let class = &self.classes[m.class];
            let law = &class.law;
            let t = day + class.offset;
            let t2 = end + class.offset;
            let ratio = law.modulus(t2);
            let r = concrete_share(m.e28 * (ratio + m.ratio) * 0.5, m.area, m.steel, m.bars);
            let el = &v.frames(base)[b];
            let elastic = el.deformations(
                v.element_u(b, &el.nodes, base.block(b), u)
                    .try_into()
                    .unwrap(),
            );
            let mut d = crept[b];
            d[0] = r * (d[0] + (law.strain(t2) - law.strain(t)) * el.props.l);
            let width = if s.model.frames[b].kind == FrameKind::Truss {
                1
            } else {
                6
            };
            for i in 0..width {
                d[i] += (1. - m.ratio / ratio) * elastic[i]
            }
            let mut own = el.own_motion(&d[..width]);
            if let Some(old) = &v.parts[b].as_ref().unwrap().time {
                for (x, y) in own.iter_mut().zip(&old.own) {
                    *x += y
                }
            }
            // Curvature of the loads themselves is missing from the six end deformations.
            // The modulus change acts on the whole strain. Bars reduce only axial creep.
            let growth = m.ratio.recip() - ratio.recip();
            for load in &mut m.applied {
                let dp = if !self.end_forces && m.creep.is_some() {
                    class.delta[load.event - class.first]
                } else {
                    0.
                };
                load.axial += growth + r * dp;
                load.transverse += growth + dp;
            }
            if ratio != m.ratio {
                v.scale_frame(b, base, self.changed.get(&b), ratio);
                m.ratio = ratio;
                rebuild |= (ratio / m.factored - 1.).abs() > 0.02;
            }
            v.set_time(s, base, b, own);
            let block = base.block(b);
            let time = v.parts[b].as_mut().unwrap().time.as_mut().unwrap();
            if !m.applied.is_empty() {
                let mut curve = Box::<FreeCurve>::default();
                for load in &m.applied {
                    load.add_curve(ratio, &mut curve)
                }
                time.curve = Some(curve);
            }
            for (i, f) in time.force.iter().enumerate() {
                if let Some(eq) = s.map.eq[block.dof(i)] {
                    rhs[eq] += f
                }
            }
        }
        let sums = self.resources.map(&self.walls, |w| {
            let mut d = [0.; 18];
            if let Some(c) = &w.creep {
                let class = &classes[w.class];
                for (&dp, row) in class.delta[c.first - class.first..]
                    .iter()
                    .zip(c.weights.chunks_exact(c.last.len()))
                {
                    for (a, b) in d.iter_mut().zip(row) {
                        *a += dp * b
                    }
                }
            }
            d
        });
        for (w, mut sum) in self.walls.iter_mut().zip(sums) {
            let class = &classes[w.class];
            let t = day + class.offset;
            let t2 = end + class.offset;
            let ratio = class.law.modulus(t2);
            let d = &mut sum[..6 * (w.nodes.len() - 1)];
            w.restrain(
                d,
                class.law.strain(t2) - class.law.strain(t),
                0.5 * (ratio + w.ratio),
            );
            if ratio != w.ratio {
                let elastic = w.elastic(base, v, u);
                for (x, y) in d.iter_mut().zip(&elastic[6..]) {
                    *x += (1. - w.ratio / ratio) * y
                }
                w.ratio = ratio;
                rebuild |= (ratio / w.factored - 1.).abs() > 0.02;
                w.scale(s, base, v, self.references.get(&w.b));
            }
            let mut own = w.own(d);
            if let Some(old) = &v.parts[w.b].as_ref().unwrap().time {
                for (x, y) in own.iter_mut().zip(&old.own) {
                    *x += y
                }
            }
            w.install(s, base, v, own);
            let block = base.block(w.b);
            for (i, f) in v.parts[w.b]
                .as_ref()
                .unwrap()
                .time
                .as_ref()
                .unwrap()
                .force
                .iter()
                .enumerate()
            {
                if let Some(eq) = s.map.eq[block.dof(i)] {
                    rhs[eq] += f
                }
            }
        }

        (rebuild, rhs.iter().map(|x| x * x).sum::<f64>().sqrt())
    }
}

#[derive(Default, Clone)]
struct Members {
    objects: HashSet<Id>,
    sections: Vec<Id>,
}
impl Members {
    fn add(&mut self, id: &Id, section: &Id) {
        self.objects.insert(id.clone());
        if !self.sections.contains(section) {
            self.sections.push(section.clone())
        }
    }
    fn description(&self, one: &str, many: &str) -> String {
        let n = self.objects.len();
        let k = self.sections.len();
        let names = self.names();
        format!(
            "{n} {} of {k} section{}: {names}",
            if n == 1 { one } else { many },
            if k == 1 { "" } else { "s" }
        )
    }
    fn names(&self) -> String {
        let k = self.sections.len();
        let names = self
            .sections
            .iter()
            .take(5)
            .map(|id| id.0.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let more = if k > 5 {
            format!(" and {} more", k - 5)
        } else {
            String::new()
        };
        format!("{names}{more}")
    }
}

#[derive(Default, Clone)]
pub(crate) struct Report {
    wall_bars: Members,
    ends: HashSet<Id>,
    assumed: Members,
    beams: Members,
    young: HashSet<Id>,
    young_walls: HashSet<Id>,
    first_young: Option<String>,
    area: Option<Id>,
    previous: Vec<EndForces>,
    steps: usize,
    moved: HashSet<Id>,
    worst: Option<(f64, Id, String)>,
    worst_wall: bool,
    moved_walls: HashSet<Id>,
    panels: Vec<(Kind, usize, [f64; 3])>,
    /// The share of the building's height, the joint and the stage.
    leaning: Option<(f64, Id, String)>,
}

/// P, M2 and M3 at each end, in the section axes.
type EndForces = [f64; 6];
fn forces(b: usize, base: StageBase<'_>, v: &StageView, u: &[f64], loads: &Loaded) -> EndForces {
    let e = &v.frames(base)[b];
    let ug = v
        .element_u(b, &e.nodes, base.block(b), u)
        .try_into()
        .unwrap();
    let (f, _, _) = e.end_forces_at(ug, &loads.fixed[b], &loads.elem_loads[b]);
    let (s, c) = e.turn.sin_cos();
    [
        f[0],
        c * f[4] - s * f[5],
        s * f[4] + c * f[5],
        f[6],
        c * f[10] - s * f[11],
        s * f[10] + c * f[11],
    ]
}
impl Report {
    pub fn stage(&mut self, s: &Structure, parts: &StageParts, label: &str) {
        let m = s.model;
        let young = self.young.len() + self.young_walls.len();
        if young > 0 && self.first_young.is_none() {
            self.first_young = Some(label.into())
        }
        if self.area.is_none() {
            self.area = parts
                .add
                .iter()
                .flat_map(|list| &list.areas)
                .filter_map(|id| s.area_index.get(id))
                .filter(|&&ai| !s.timed_wall(ai))
                .filter_map(|&ai| m.area_section(&m.areas[ai].section))
                .filter_map(|s| m.material(&s.material))
                .find(|m| m.time.as_ref().is_some_and(|t| t.active()))
                .map(|m| m.id.clone());
        }
    }
    /// The forces at the start of a time step. A wall with fibers is left out: its elastic part alone is not
    /// its force.
    pub fn start(
        &mut self,
        s: &Structure,
        base: StageBase<'_>,
        v: &StageView,
        u: &[f64],
        loads: &Loaded,
    ) {
        self.panels.clear();
        for (kind, ai, b) in base
            .shells
            .iter()
            .enumerate()
            .filter(|(_, e)| e.fibers.is_none())
            .map(|(i, e)| (Kind::Panel(i), e.area, v.shell_block_index(i)))
            .chain(
                base.simplified_walls
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.fibers.is_none())
                    .map(|(i, e)| (Kind::Simple(i), e.area, v.swall_block_index(i))),
            )
        {
            if v.parts[b].is_some() && s.timed_wall(ai) {
                self.panels.push((kind, ai, kind.mean_force(base, v, u)));
            }
        }
        self.previous = (0..base.frames.len())
            .map(|b| {
                if v.frame_present(b) {
                    forces(b, base, v, u, loads)
                } else {
                    [0.; 6]
                }
            })
            .collect();
    }
    pub fn check(
        &mut self,
        m: &Model,
        base: StageBase<'_>,
        v: &StageView,
        u: &[f64],
        loads: &Loaded,
        label: &str,
    ) {
        // The least strain that counts: a structure without load holds nothing but round-off.
        const LEAST: f64 = 1e-6;
        let mut changes = Vec::new();
        let mut peak = 0_f64;
        for (b, old) in self.previous.iter_mut().enumerate() {
            if !v.frame_present(b) {
                continue;
            }
            let frame = &m.frames[b];
            let sec = m
                .section(v.frame_section(b).unwrap_or(&frame.section))
                .unwrap();
            let scale = |i: f64| if i > 0. { (sec.A / i).sqrt() } else { 0. };
            let size = |f: EndForces| {
                let larger = |i: usize| f[i].abs().max(f[i + 3].abs());
                larger(0) + larger(1) * scale(sec.I22) + larger(2) * scale(sec.I33)
            };
            let next = forces(b, base, v, u, loads);
            let initial = size(*old);
            let change = size(std::array::from_fn(|i| next[i] - old[i]));
            *old = next;
            if initial > 0. {
                let stress = initial / sec.A;
                peak = peak.max(stress);
                if change > 0.2 * initial && stress > LEAST * v.frames(base)[b].props.e {
                    changes.push((
                        stress,
                        change / initial,
                        frame.object.as_ref().unwrap_or(&frame.id),
                    ))
                }
            }
        }
        let mut counted = false;
        for (_, share, id) in changes
            .into_iter()
            .filter(|(stress, _, _)| *stress >= 0.01 * peak)
        {
            counted = true;
            self.moved.insert(id.clone());
            if self.worst.as_ref().is_none_or(|(old, _, _)| share > *old) {
                self.worst_wall = false;
                self.worst = Some((share, id.clone(), label.to_owned()))
            }
        }
        let mut peak = 0_f64;
        let mut changes = Vec::new();
        for (kind, ai, old) in &mut self.panels {
            let a = &m.areas[*ai];
            let sec = m
                .area_section(v.changed_area_sections.get(ai).unwrap_or(&a.section))
                .unwrap();
            let (mid, t) = sec.analysed();
            let next = kind.mean_force(base, v, u);
            let size = |f: [f64; 3]| axes::dot(f, f).sqrt();
            let initial = size(*old);
            let change = size(axes::sub(next, *old));
            *old = next;
            let stress = initial / t;
            peak = peak.max(stress);
            if change > 0.2 * initial && stress > LEAST * m.material(mid).unwrap().e {
                changes.push((stress, change / initial, a.object.as_ref().unwrap_or(&a.id)));
            }
        }
        for (_, share, id) in changes
            .into_iter()
            .filter(|(stress, _, _)| *stress >= 0.01 * peak)
        {
            counted = true;
            self.moved_walls.insert(id.clone());
            if self.worst.as_ref().is_none_or(|(old, _, _)| share > *old) {
                self.worst_wall = true;
                self.worst = Some((share, id.clone(), label.to_owned()));
            }
        }
        self.steps += usize::from(counted);
    }

    /// With P-Delta: the most a joint has gone sideways while the days of a stage passed. Under loads close to
    /// what the parts can hold upright creep makes them lean on and on, and every step is still in balance.
    pub fn lean(&mut self, m: &Model, from: &[f64], to: &[f64], label: &str) {
        // The share of the building's height from which such a movement is no longer a small one.
        const MOST: f64 = 0.05;
        let (low, high) = m
            .nodes
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), n| (l.min(n.z), h.max(n.z)));
        if self.leaning.is_some() || high <= low {
            return;
        }
        let side = |n: usize| (to[6 * n] - from[6 * n]).hypot(to[6 * n + 1] - from[6 * n + 1]);
        let (far, n) = (0..m.nodes.len()).fold((0., 0), |(far, at), n| {
            let d = side(n);
            if d > far {
                (d, n)
            } else {
                (far, at)
            }
        });
        let share = far / (high - low);
        if share > MOST {
            self.leaning = Some((share, m.nodes[n].id.clone(), label.to_owned()))
        }
    }

    pub fn notes(&self, case: &Id, out: &mut Vec<String>) {
        if !self.ends.is_empty() {
            let n = self.ends.len();
            let who = if n == 1 {
                "frame creeps from its end forces: its moments"
            } else {
                "frames creep from their end forces: their moments"
            };
            out.push(format!("Staged case {case}: {n} {who} depend on the number of time steps and on the number of pieces of a member"))
        }
        if !self.assumed.objects.is_empty() {
            out.push(format!(
                "Staged case {case}: 1 % of bars assumed for creep in {}",
                self.assumed
                    .description("column or inclined member", "columns and inclined members")
            ))
        }
        if !self.beams.objects.is_empty() {
            out.push(format!(
                "Staged case {case}: bars are not counted for creep in beams: {}",
                self.beams.description("beam", "beams")
            ))
        }
        if !self.wall_bars.sections.is_empty() {
            let n = self.wall_bars.sections.len();
            let names = self.wall_bars.names();
            out.push(format!("Staged case {case}: 0.25 % of bars each way assumed for creep in {n} wall section{}: {names}",if n==1{""}else{"s"}))
        }
        if let Some(m) = &self.area {
            out.push(format!("Staged case {case}: slabs do not creep, shrink or gain strength in this version (material {m})"))
        }
        if let Some(label) = &self.first_young {
            let (n, k) = (self.young.len(), self.young_walls.len());
            let count = |n: usize, one: &str| match n {
                0 => None,
                1 => Some(format!("1 {one}")),
                n => Some(format!("{n} {one}s")),
            };
            let what = [count(n, "frame"), count(k, "wall")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" and ");
            let (come, whose) = if n + k == 1 {
                ("comes", "its")
            } else {
                ("come", "their")
            };
            out.push(format!("Warning: staged case {case}: {what} {come} in at an age of 0 days (stage {label}): concrete loaded then creeps many times more than at 28 days: give {whose} age"))
        }
        if let Some((share, id, label)) = &self.leaning {
            out.push(format!("Warning: staged case {case}: joint {id} goes on leaning by {share:.2} of the building's height while the days of stage {label} pass: the loads are close to what the creeping parts can hold upright. P-Delta is for small movements: do not use the results from this stage on"))
        }
        if let Some((share, id, label)) = &self.worst {
            let n = self.moved.len();
            let steps = self.steps;
            let plural = |n| if n == 1 { "" } else { "s" };
            let walls = self.moved_walls.len();
            let mut groups = vec![];
            if n > 0 {
                groups.push(format!("{n} frame{}", plural(n)))
            }
            if walls > 0 {
                groups.push(format!("{walls} wall{}", plural(walls)))
            }
            let groups = groups.join(" and ");
            let kind = if self.worst_wall { "wall" } else { "frame" };
            out.push(format!("Staged case {case}: in {steps} time step{} the forces of {groups} moved by more than a fifth in one step (the most: {kind} {id}, stage {label}, {share:.2}): take more time_steps, or split the days over several stages, the short ones first",plural(steps)))
        }
    }
}

/// What a wall's concrete is in: its element, a tie of a joint on its edge, a spring at its corner.
#[derive(Clone, Copy)]
enum Kind {
    Panel(usize),
    Simple(usize),
    Edge(usize),
    Corner(usize),
}
/// The element or connection of a changed section, at 28 days.
#[derive(Clone)]
enum Reference {
    Panel(Box<ShellEl>),
    Simple(Box<crate::structure::simplified_wall_el::SimplifiedWallEl>),
    Spring(Vec<f64>),
}
/// One block made of a wall's concrete. Its deformation: the movement of every corner but the first, less the
/// rigid movement of the first, 6 numbers each.
#[derive(Clone)]
struct Wall {
    b: usize,
    kind: Kind,
    class: usize,
    ratio: f64,
    factored: f64,
    nodes: Vec<usize>,
    axes: axes::Axes,
    points: Vec<axes::Vec3>,
    arms: Option<Vec<axes::Vec3>>,
    bars: Option<Bars>,
    creep: Option<Creep>,
}
/// Poisson's ratio of the balance, and each way the bars' stiffness over the concrete's at 28 days.
#[derive(Clone)]
struct Bars {
    nu: f64,
    vertical: f64,
    horizontal: f64,
}

impl Wall {
    // Relative to the translation and rotation of corner one, at the ends of the arms.
    fn elastic(&self, base: StageBase<'_>, v: &StageView, u: &[f64]) -> Vec<f64> {
        let mut x = v.element_u(self.b, &self.nodes, base.block(self.b), u);
        if let Some(a) = &self.arms {
            arms::to_ends(&mut x, a)
        }
        for q in x.as_chunks_mut::<3>().0 {
            *q = axes::to_local(&self.axes, *q)
        }
        let rot = [x[3], x[4], x[5]];
        for (i, p) in self.points.iter().enumerate().skip(1) {
            let shift = axes::cross(rot, *p);
            for j in 0..6 {
                x[6 * i + j] -= x[j] + if j < 3 { shift[j] } else { 0. }
            }
        }
        x
    }
    fn own(&self, d: &[f64]) -> Vec<f64> {
        let mut x = vec![0.; 6 * self.nodes.len()];
        for (q, p) in x[6..]
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(d.as_chunks::<3>().0)
        {
            *q = axes::to_global(&self.axes, *p)
        }
        if let Some(a) = &self.arms {
            arms::from_ends(&mut x, a)
        }
        x
    }
    // Integrate the symmetric gradient along the boundary. Only this constant
    // strain is restrained by steel. Keep bending, shear and the residual field.
    fn restrain(&self, d: &mut [f64], shrink: f64, ec: f64) {
        let Some(bars) = &self.bars else { return };
        let mut area = 0.;
        let (mut xx, mut yy, mut xy) = (0., 0., 0.);
        let n = self.points.len();
        let disp = |i: usize, j: usize| if i == 0 { 0. } else { d[(i - 1) * 6 + j] };
        for i in 0..n {
            let j = (i + 1) % n;
            let [x, y, _] = self.points[i];
            let [a, b, _] = self.points[j];
            area += x * b - y * a;
            let u = disp(i, 0) + disp(j, 0);
            let v = disp(i, 1) + disp(j, 1);
            xx += u * (b - y);
            yy -= v * (a - x);
            xy += v * (b - y) - u * (a - x);
        }
        let (s, c) = (self.axes[0][2], self.axes[1][2]);
        let l = s.hypot(c);
        let (s, c) = (s / l, c / l);
        let ev = (s * s * xx + c * c * yy + s * c * xy) / area + shrink;
        let eh = (c * c * xx + s * s * yy - s * c * xy) / area + shrink;
        // (D+S)^-1 S times the trial strain, divided through by Ec.
        let v = bars.vertical / ec;
        let h = bars.horizontal / ec;
        let nu = bars.nu;
        let det = 1. + v + h + v * h * (1. - nu * nu);
        let dv = shrink - ((1. + h * (1. - nu * nu)) * v * ev - nu * h * eh) / det;
        let dh = shrink - ((1. + v * (1. - nu * nu)) * h * eh - nu * v * ev) / det;
        for (q, &[x, y, _]) in d.as_chunks_mut::<6>().0.iter_mut().zip(&self.points[1..]) {
            let vertical = dv * (s * x + c * y);
            let horizontal = dh * (c * x - s * y);
            q[0] += s * vertical + c * horizontal;
            q[1] += c * vertical - s * horizontal;
        }
    }
    fn scale(
        &self,
        s: &Structure,
        base: StageBase<'_>,
        v: &mut StageView,
        reference: Option<&(Reference, Block)>,
    ) {
        let ratio = self.ratio;
        let spring = |k: &[f64]| {
            let source = if let Some((Reference::Spring(x), _)) = reference {
                x.as_slice()
            } else {
                k
            };
            source.iter().map(|x| x * ratio).collect()
        };
        match self.kind {
            Kind::Panel(i) => {
                let source = if let Some((Reference::Panel(x), _)) = reference {
                    x.as_ref()
                } else {
                    &base.shells[i]
                };
                v.shells.get_or_insert_with(|| base.shells.to_vec())[i] = source.scaled(ratio);
            }
            Kind::Simple(i) => {
                let source = if let Some((Reference::Simple(x), _)) = reference {
                    x.as_ref()
                } else {
                    &base.simplified_walls[i]
                };
                v.simplified_walls
                    .get_or_insert_with(|| base.simplified_walls.to_vec())[i] =
                    source.scaled(ratio);
            }
            Kind::Edge(i) => {
                v.edge_ties.get_or_insert_with(|| s.edge_ties.clone())[i].k =
                    spring(&s.edge_ties[i].k)
            }
            Kind::Corner(i) => {
                v.wall_joints.get_or_insert_with(|| s.wall_joints.clone())[i].k =
                    spring(&s.wall_joints[i].k)
            }
        }
        let mut block = reference
            .map_or_else(|| base.block(self.b), |(_, k)| k)
            .clone();
        for x in &mut block.k {
            *x *= ratio
        }
        v.changed_blocks.insert(self.b, block);
    }
    fn install(&self, s: &Structure, base: StageBase<'_>, v: &mut StageView, own: Vec<f64>) {
        let k = match self.kind {
            Kind::Panel(i) => &v.shells(base)[i].k_global,
            Kind::Simple(i) => &v.simplified_walls(base)[i].k_global,
            Kind::Edge(i) => &v.edge_ties(s)[i].k,
            Kind::Corner(i) => &v.wall_joints(s)[i].k,
        };
        let time = StageView::time_force(s, base.block(self.b), own, &self.nodes, k);
        v.parts[self.b].as_mut().unwrap().time = Some(time);
    }
}

impl Kind {
    fn mean_force(self, base: StageBase<'_>, v: &StageView, u: &[f64]) -> [f64; 3] {
        let at = |b: usize, nodes: &[usize], arm: &Option<Vec<[f64; 3]>>| {
            let mut x = v.element_u(b, nodes, base.block(b), u);
            if let Some(a) = arm {
                arms::to_ends(&mut x, a)
            }
            x
        };
        let rows = match self {
            Self::Panel(i) => {
                let el = &v.shells(base)[i];
                el.shell
                    .corner_forces(&at(v.shell_block_index(i), &el.nodes, &el.arm))
            }
            Self::Simple(i) => {
                let el = &v.simplified_walls(base)[i];
                el.wall
                    .corner_forces(&at(v.swall_block_index(i), &el.nodes, &el.arm))
            }
            _ => unreachable!(),
        };
        std::array::from_fn(|j| rows.iter().map(|r| r[j]).sum::<f64>() / rows.len() as f64)
    }
}
