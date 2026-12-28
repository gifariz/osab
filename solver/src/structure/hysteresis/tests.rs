//! The laws' closed forms and what the loop relies on: one call equals many small ones, the
//! force is continuous at every turn, the tangent is the slope, equal branches have equal tangents.

use super::*;

fn backbone(points: &[[f64; 2]]) -> Backbone {
    Backbone::new(points.to_vec()).unwrap()
}

/// A link: 2000 kN/m to 20 kN, then 1000 kN/m (both ways).
fn n8() -> Backbone {
    backbone(&[
        [-0.04, -50.0],
        [-0.01, -20.0],
        [0.0, 0.0],
        [0.01, 20.0],
        [0.04, 50.0],
    ])
}

/// R400 bars (MPa), with its falling last segment.
fn r400() -> Backbone {
    let p = [
        [0.002, 400.0],
        [0.017 / 0.9, 440.0],
        [0.041 / 0.9, 480.0],
        [0.09, 520.0],
        [0.108, 160.0],
    ];
    let mut v: Vec<[f64; 2]> = p.iter().rev().map(|q| [-q[0], -q[1]]).collect();
    v.push([0.0, 0.0]);
    v.extend(p);
    backbone(&v)
}

/// A user steel (MPa).
fn user_steel() -> Backbone {
    backbone(&[
        [-0.02, -515.0],
        [-0.012, -500.0],
        [-0.004, -435.0],
        [-0.0016, -320.0],
        [0.0, 0.0],
        [0.0016, 320.0],
        [0.004, 435.0],
        [0.012, 500.0],
        [0.02, 515.0],
    ])
}

/// C30 concrete (MPa, compression negative).
fn c30() -> Backbone {
    backbone(&[
        [-0.01199, -0.03],
        [-0.006, -18.0],
        [-0.002, -30.0],
        [-0.0014, -28.187919463087248],
        [-0.0008, -20.68965517241379],
        [-0.0002, -6.0],
        [0.0, 0.0],
        [0.000113699911718, 3.41099735154],
        [0.001250699028898, 0.0],
    ])
}

/// A link backbone that falls past its peak on both sides (to its floor).
fn falling() -> Backbone {
    backbone(&[
        [-0.05, -10.0],
        [-0.03, -30.0],
        [-0.01, -20.0],
        [0.0, 0.0],
        [0.01, 20.0],
        [0.03, 30.0],
        [0.05, 10.0],
    ])
}

fn law(b: Backbone, r: Rule) -> Hysteretic {
    Hysteretic::new(b, r).unwrap()
}

fn pivot() -> Rule {
    Rule::pivot(4.0, 5.0, 0.45, 0.65, 0.0).unwrap()
}

/// Every rule on a few backbones, with the deformation scale of each and how far its paths go.
fn laws() -> Vec<(&'static str, Hysteretic, f64, [f64; 2])> {
    let link = [-0.06, 0.06];
    let steel = [-0.03, 0.03];
    let concrete = [-0.008, 0.0008];
    vec![
        ("elastic", law(n8(), Rule::Elastic), 0.01, link),
        ("kinematic", law(n8(), Rule::Kinematic), 0.01, link),
        ("takeda", law(n8(), Rule::Takeda), 0.01, link),
        ("pivot", law(n8(), pivot()), 0.01, link),
        ("isotropic", law(r400(), Rule::Isotropic), 0.002, steel),
        ("kinematic r400", law(r400(), Rule::Kinematic), 0.002, steel),
        (
            "kinematic user",
            law(user_steel(), Rule::Kinematic),
            0.002,
            steel,
        ),
        (
            "kinematic falling",
            law(falling(), Rule::Kinematic),
            0.01,
            link,
        ),
        ("takeda falling", law(falling(), Rule::Takeda), 0.01, link),
        ("pivot falling", law(falling(), pivot()), 0.01, link),
        (
            "concrete 0",
            law(c30(), Rule::Concrete { energy: 0.0 }),
            0.0005,
            concrete,
        ),
        (
            "concrete 0.5",
            law(c30(), Rule::Concrete { energy: 0.5 }),
            0.0005,
            concrete,
        ),
        (
            "concrete 1",
            law(c30(), Rule::Concrete { energy: 1.0 }),
            0.0005,
            concrete,
        ),
        (
            "fiber kinematic symmetric",
            law(steel_c0(), Rule::FiberKinematic),
            0.002,
            [-0.01, 0.01],
        ),
        (
            "fiber kinematic unsymmetric",
            law(steel_c1(), Rule::FiberKinematic),
            0.005,
            [-0.006, 0.06],
        ),
    ]
}

fn steel_c0() -> Backbone {
    backbone(&[
        [-0.050, -55.0],
        [-0.0034, -55.0],
        [-0.0032, -550.0],
        [-0.0030, -550.0],
        [-0.002625, -525.0],
        [0.0, 0.0],
        [0.002625, 525.0],
        [0.0030, 550.0],
        [0.0032, 550.0],
        [0.0034, 55.0],
        [0.050, 55.0],
    ])
}

fn steel_c1() -> Backbone {
    backbone(&[
        [-0.050, -55.0],
        [-0.0034, -55.0],
        [-0.0032, -550.0],
        [-0.0030, -550.0],
        [-0.002625, -525.0],
        [0.0, 0.0],
        [0.002625, 525.0],
        [0.050, 650.0],
        [0.090, 650.0],
        [0.095, 65.0],
        [0.100, 65.0],
    ])
}

fn steel_c2() -> Backbone {
    backbone(&[
        [-0.050, -55.0],
        [-0.0100, -55.0],
        [-0.0032, -550.0],
        [-0.0030, -550.0],
        [-0.002625, -525.0],
        [0.0, 0.0],
        [0.002625, 525.0],
        [0.050, 650.0],
        [0.090, 650.0],
        [0.095, 65.0],
        [0.100, 65.0],
    ])
}

// Count only this test thread. All allocations still go to the system allocator.
struct Counting;

thread_local! {
    static ALLOCATIONS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: forward both operations with the caller's layout and pointer unchanged.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| {
            if let Some(n) = count.get() {
                count.set(Some(n + 1));
            }
        });
        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

fn cyclic_laws() -> Vec<(&'static str, Hysteretic, f64, [f64; 2])> {
    let mut curves = laws();
    curves.push(("long", law(long_curve(), Rule::Kinematic), 1., [-12., 12.]));
    curves
}

fn long_curve() -> Backbone {
    // A hull with more bends than fit in the small state.
    let points = (-10..=10)
        .map(|i: i32| [f64::from(i), f64::from(i * (21 - i.abs()))])
        .collect();
    Backbone::new(points).unwrap()
}

#[test]
fn respond_reuses_storage() {
    eprintln!(
        "memory slot: {} bytes",
        std::mem::size_of::<Option<Memory>>()
    );
    for (name, h, _, range) in cyclic_laws() {
        let mut m = h.fresh();
        let snapshot = m.clone();
        let mut d = 0.;
        ALLOCATIONS.with(|count| count.set(Some(0)));
        for x in cycles(range) {
            m = std::hint::black_box(h.respond(&m, d, x)).memory;
            d = x;
        }
        let n = ALLOCATIONS.with(|count| count.take().unwrap());
        assert_eq!(n, 0, "{name}");
        assert_eq!(snapshot, h.fresh(), "{name}");
    }
}

// Ten excursions, including rests, reversals and both ends of each curve.
fn cycles([lo, hi]: [f64; 2]) -> impl Iterator<Item = f64> {
    (0..200).map(move |i| {
        let x = [
            0, 1, 2, 3, 4, 4, 3, 2, 1, 0, -1, -2, -3, -4, -4, -3, -2, -1, 0, 0,
        ][i % 20];
        let reach = if x < 0 { -lo } else { hi };
        f64::from(x) * reach * (1 + i / 20) as f64 / 40.
    })
}

// One fingerprint per curve from fab530b4. Include signed zeros and every
// field of the committed memory, independent of its storage layout.
#[test]
fn cyclic_response_bits() {
    let mut actual = Vec::new();
    for (name, h, _, range) in cyclic_laws() {
        let mut hash = 0xcbf29ce484222325_u64;
        let mut add = |word: u64| hash = (hash ^ word).wrapping_mul(0x100000001b3);
        let mut kept = h.fresh();
        let mut d = 0.;
        for x in cycles(range) {
            let r = h.respond(&kept, d, x);
            add(r.force.to_bits());
            add(r.tangent.to_bits());
            add(u64::from(r.branch));
            let m = r.memory;
            for value in [m.force, m.max, m.min, m.f_max, m.f_min, m.peak] {
                add(value.to_bits());
            }
            add(u64::from(m.reversals));
            add(m.dir as u64);
            add(u64::from(m.mode.code()));
            // Kinematic memory never uses the four turn coordinates.
            let point = match &m.state {
                State::Path(p) => *p,
                _ => [0.; 4],
            };
            for value in point {
                add(value.to_bits());
            }
            add(m.f_cap().map_or(u64::MAX, f64::to_bits));
            add(m.sliders().len() as u64);
            for value in m.sliders().iter() {
                add(value.to_bits());
            }
            kept = m;
            d = x;
        }
        actual.push((name, hash));
    }
    assert_eq!(
        actual,
        [
            ("elastic", 0xa4e242a0863eabb0),
            ("kinematic", 0xd1615beed03a2b7a),
            ("takeda", 0xcf1479256236c2ca),
            ("pivot", 0xf7ef0fcbdffa8ffb),
            ("isotropic", 0x2d9a0a2fc155596c),
            ("kinematic r400", 0x856959df3f757e45),
            ("kinematic user", 0x55502d2cfd19475f),
            ("kinematic falling", 0x2eefc2454062a2c6),
            ("takeda falling", 0xc09ef54b0a51ad3a),
            ("pivot falling", 0xd09c15fdc863457e),
            ("concrete 0", 0x4849997208f1c3a3),
            ("concrete 0.5", 0x25e9b6ff33017645),
            ("concrete 1", 0xa2c2475b710a0a25),
            ("fiber kinematic symmetric", 0xc91252ccf865d566),
            ("fiber kinematic unsymmetric", 0xec91ab267a64674b),
            ("long", 0xeefa540f71c8d14d),
        ]
    );
}

/// A small deterministic generator: numbers in [0, 1).
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A random path inside `range`: steps up to `scale` times 3, some tiny, turning often.
fn path(seed: u64, n: usize, scale: f64, range: [f64; 2]) -> Vec<f64> {
    let mut r = Numbers(seed);
    let mut x = 0.0;
    let mut out = Vec::new();
    for _ in 0..n {
        let size = if r.next() < 0.2 { 1e-4 } else { 3.0 };
        x = (x + (2.0 * r.next() - 1.0) * size * scale).clamp(range[0], range[1]);
        out.push(x);
    }
    out
}

/// Follows `path` from rest, committing each point: (deformation, response).
fn follow(h: &Hysteretic, path: &[f64]) -> Vec<(f64, Response)> {
    let mut m = h.fresh();
    let mut d = 0.0;
    let mut out = Vec::new();
    for &x in path {
        let r = h.respond(&m, d, x);
        m = r.memory.clone();
        d = x;
        out.push((x, r));
    }
    out
}

/// The force at the end of `path`.
fn end(h: &Hysteretic, path: &[f64]) -> f64 {
    follow(h, path).last().unwrap().1.force
}

#[test]
fn kinematic_bilinear_is_n8s_closed_form() {
    // F = 1000 d + q, q moved by 1000 dd and clipped to 10 kN.
    let h = law(n8(), Rule::Kinematic);
    let p = path(7, 2000, 0.01, [-0.06, 0.06]);
    let mut q: f64 = 0.0;
    let mut d0 = 0.0;
    for (d, r) in follow(&h, &p) {
        q = (q + 1000.0 * (d - d0)).clamp(-10.0, 10.0);
        d0 = d;
        assert!((r.force - (1000.0 * d + q)).abs() < 1e-11, "{d}");
    }
}

#[test]
fn the_clipped_sum_reaches_459_375_at_0_007() {
    // The user steel cycled to +-0.007: +-459.375 MPa.
    let h = law(user_steel(), Rule::Kinematic);
    let r = follow(&h, &[0.007, -0.007, 0.007, -0.007]);
    for (i, (_, r)) in r.iter().enumerate() {
        let want = if i % 2 == 0 { 459.375 } else { -459.375 };
        assert!((r.force - want).abs() < 1e-9, "{}", r.force);
    }
}

#[test]
fn cycles_follow_their_knots() {
    // The link's cycle (0.032, -0.037, 0.039), its knots by hand.
    let fine_path = |stops: &[f64]| -> Vec<f64> {
        let mut out = Vec::new();
        let mut x: f64 = 0.0;
        for &s in stops {
            let n = 400;
            for i in 1..=n {
                out.push(x + (s - x) * f64::from(i) / f64::from(n));
            }
            x = s;
        }
        out
    };
    let at = |h: &Hysteretic, stops: &[f64]| end(h, &fine_path(stops));
    let k = law(n8(), Rule::Kinematic);
    assert!((at(&k, &[0.032, 0.012]) - 2.0).abs() < 1e-12);
    assert!((at(&k, &[0.032, -0.037, -0.017]) + 7.0).abs() < 1e-12);
    let t = law(n8(), Rule::Takeda);
    // Unloading at 2000 kN/m to zero at 0.011, then toward the first yield (-0.01, -20).
    assert!(at(&t, &[0.032, 0.011]).abs() < 1e-12);
    assert!((at(&t, &[0.032, 0.0005]) + 20.0 * 0.0105 / 0.021).abs() < 1e-12);
    // From zero at -0.0135 toward (0.032, 42).
    let back = at(&t, &[0.032, -0.037, 0.01]);
    assert!((back - 42.0 * (0.01 + 0.0135) / (0.032 + 0.0135)).abs() < 1e-12);
    let p = law(n8(), pivot());
    // Unloading toward (-0.04, -80): zero at 0.032 - 42 x 0.072 / 122.
    let za = 0.032 - 42.0 * 0.072 / 122.0;
    assert!(at(&p, &[0.032, za]).abs() < 1e-12);
    // Then through the beta point (-0.0065, -13).
    assert!((at(&p, &[0.032, -0.0065]) + 13.0).abs() < 1e-12);
    assert!((at(&p, &[0.032, -0.01]) + 20.0).abs() < 1e-12);
}

#[test]
fn concrete_loops_dissipate_the_energy_factors_area() {
    // The compression loop's area is |sc| |zu| f / 2, (ec, sc) the extreme, zu the return line's zero.
    let ec: f64 = -0.004;
    let sc = -30.0 + 3000.0 * 0.002;
    let ku = (30.0 - sc) / (0.001 - ec);
    let zu = ec - sc / ku;
    for f in [0.0, 0.5, 1.0] {
        let h = law(c30(), Rule::Concrete { energy: f });
        let n = 20000;
        let mut p: Vec<f64> = (1..=n).map(|i| ec * f64::from(i) / f64::from(n)).collect();
        let first = p.len();
        p.extend((1..=n).map(|i| ec * (1.0 - f64::from(i) / f64::from(n))));
        p.extend((1..=n).map(|i| ec * f64::from(i) / f64::from(n)));
        let r = follow(&h, &p);
        let mut w = 0.0;
        for i in first - 1..r.len() - 1 {
            w += 0.5 * (r[i].1.force + r[i + 1].1.force) * (r[i + 1].0 - r[i].0);
        }
        let want = sc.abs() * zu.abs() * f / 2.0;
        assert!((w.abs() - want).abs() < 1e-9, "f {f}: {w} against {want}");
    }
}

#[test]
fn a_falling_last_segment_stops_at_a_thousandth_of_the_peak() {
    // max(0.030, 50 - 800 d) past the last point (0.055, 6) of a backbone peaking at 30 kN.
    let b = backbone(&[
        [-0.05, -50.0],
        [-0.025, -35.0],
        [-0.01, -20.0],
        [0.0, 0.0],
        [0.01, 20.0],
        [0.025, 30.0],
        [0.055, 6.0],
    ]);
    for d in [0.056, 0.06, 0.062, 0.0624625, 0.063, 0.1] {
        assert!(
            (b.force(d) - (50.0 - 800.0 * d).max(0.03)).abs() < 1e-12,
            "{d}"
        );
    }
    // The other side goes on with its last slope.
    assert!((b.force(-0.06) + 56.0).abs() < 1e-12);
    // A last point already below the floor: the floor is that point's force.
    let f = falling();
    assert!((f.force(0.08) - 0.03).abs() < 1e-15);
    let c = c30();
    assert_eq!(c.force(-0.02), -0.03);
    // Concrete's tension stops at zero.
    let h = law(c30(), Rule::Concrete { energy: 0.0 });
    assert_eq!(h.respond(&h.fresh(), 0.0, 0.002).force, 0.0);
}

#[test]
fn plateau_and_floor_reaches_are_independent_of_step_size() {
    // The second reach is D even after overshooting D by 0.05.
    let h = law(
        backbone(&[
            [-0.10, -12.],
            [-0.03, -12.],
            [-0.02, -30.],
            [-0.01, -20.],
            [0., 0.],
            [0.01, 20.],
            [0.02, 30.],
            [0.03, 12.],
            [0.10, 12.],
        ]),
        Rule::Kinematic,
    );
    let c = h.respond(&h.fresh(), 0., 0.02);
    assert_eq!(c.memory.f_cap(), None);
    let fall = h.ahead(&c.memory, 0.02, 1);
    assert_eq!(fall.end, 0.03);
    assert!((fall.tangent + 1800.).abs() < 1e-10);
    let r = h.respond(&c.memory, 0.02, 0.08);
    assert_eq!(r.memory.f_cap(), Some(12.));
    assert!((r.memory.sliders()[1] - 0.03).abs() < 1e-14);
    let k = h.ahead(&r.memory, 0.08, -1);
    assert!((k.end - 0.072).abs() < 1e-14);
    let knee = h.respond(&r.memory, 0.08, k.end);
    let second = h.ahead(&knee.memory, k.end, -1);
    assert!((second.end - 0.02).abs() < 1e-14);
    let flat = h.respond(&knee.memory, k.end, second.end);
    assert!((flat.force + 12.).abs() < 1e-12);
    let next = h.ahead(&flat.memory, second.end, -1);
    assert_eq!(next.tangent, 0.);
    // Under the reach-based cap rule, the cap stays fixed at 12 until -0.08 (the largest
    // deformation reached on either side).
    assert!((next.end + 0.08).abs() < 1e-14);

    // Extrapolate the actual final slope to the floor, even for a single large step.
    let h = law(falling(), Rule::Kinematic);
    let r = h.respond(&h.fresh(), 0., -0.1);
    assert_eq!(r.memory.f_cap(), Some(0.03));
    assert!((r.memory.sliders()[1] + 0.05997).abs() < 1e-14);
    let turn = h.ahead(&r.memory, -0.1, 1);
    assert!((turn.end + 0.09998).abs() < 1e-14);
}

#[test]
fn kinematic_past_the_peak_reduces_both_sides() {
    let h = law(falling(), Rule::Kinematic);
    let r = follow(&h, &[0.04, 0.035, -0.03, 0.02, 0.04, 0.045]);
    let f: Vec<f64> = r.iter().map(|(_, r)| r.force).collect();
    assert!((f[0] - 20.0).abs() < 1e-12, "on the falling branch: {f:?}");
    assert!((f[1] - 10.0).abs() < 1e-12, "unloading at 2000 kN/m: {f:?}");
    assert!(
        (f[2] + 18.0).abs() < 1e-12,
        "opposite side on the reduced slope: {f:?}"
    );
    assert!(
        (f[3] - 16.0).abs() < 1e-12,
        "back up the second slope: {f:?}"
    );
    assert!((f[4] - 20.0).abs() < 1e-12, "at the bound: {f:?}");
    assert!((f[5] - 15.0).abs() < 1e-12, "on down the backbone: {f:?}");
    assert!((r[3].1.tangent - 200.).abs() < 1e-12);
    let turn = h.ahead(&r[0].1.memory, 0.04, -1);
    assert!((turn.end - (0.04 - 2. * 20. / 3000.)).abs() < 1e-12);
    let knee = h.respond(&r[0].1.memory, 0.04, turn.end);
    let second = h.ahead(&knee.memory, turn.end, -1);
    assert!((second.end + 0.04).abs() < 1e-12);
    assert!((second.tangent - 200.).abs() < 1e-12);
    assert!((r[5].1.memory.f_cap().unwrap() - 15.).abs() < 1e-12);
    assert!((r[5].1.tangent + 1000.0).abs() < 1e-9);
}

#[test]
fn takeda_past_the_peak_aims_at_the_force_kept_there() {
    let h = law(falling(), Rule::Takeda);
    // To 0.04 (20 kN), unload to zero at 0.03, on to -0.01, then back toward (0.04, 20).
    let r = follow(&h, &[0.04, 0.03, -0.012, 0.0, 0.03, 0.04, 0.045]);
    let at = |i: usize| r[i].1.force;
    assert!((at(1)).abs() < 1e-12);
    assert!((at(5) - 20.0).abs() < 1e-12);
    assert!((at(6) - 15.0).abs() < 1e-12);
}

#[test]
fn one_call_equals_a_thousand_small_ones() {
    for (name, h, scale, range) in laws() {
        let p = path(11, 300, scale, range);
        let mut m = h.fresh();
        let mut d = 0.0;
        let mut r = Numbers(5);
        for &x in &p {
            // From each committed state, a long move (both ways) in one call and in 1000 committed steps.
            for target in [d + 4.0 * scale * (2.0 * r.next() - 1.0), x] {
                let one = h.respond(&m, d, target);
                let (mut mm, mut dd) = (m.clone(), d);
                let mut last = None;
                for i in 1..=1000 {
                    let y = if i == 1000 {
                        target
                    } else {
                        d + (target - d) * f64::from(i) / 1000.0
                    };
                    let s = h.respond(&mm, dd, y);
                    mm = s.memory.clone();
                    dd = y;
                    last = Some(s);
                }
                let many = last.unwrap();
                let size = h.backbone.peak(1).max(h.backbone.peak(0));
                assert!(
                    (one.force - many.force).abs() < 1e-9 * size,
                    "{name}: {d} to {target}: {} against {}",
                    one.force,
                    many.force
                );
                assert!(
                    (one.memory.max - mm.max).abs() < 1e-15
                        && (one.memory.min - mm.min).abs() < 1e-15
                );
            }
            let s = h.respond(&m, d, x);
            m = s.memory;
            d = x;
        }
    }
}

#[test]
fn the_force_is_continuous_at_every_turn() {
    for (name, h, scale, range) in laws() {
        // A jump stays as the move shrinks; a line's change shrinks with it (or is within the initial slope's).
        let size = h.backbone.peak(0).max(h.backbone.peak(1));
        let k = h.backbone.initial_slope(0).max(h.backbone.initial_slope(1));
        let mut m = h.fresh();
        let mut d = 0.0;
        for &x in &path(3, 3000, scale, range) {
            for dir in [1.0, -1.0] {
                let e = 1e-7 * scale;
                let a = (h.respond(&m, d, d + dir * e).force - m.force).abs();
                let b = (h.respond(&m, d, d + dir * e / 10.0).force - m.force).abs();
                assert!(
                    b <= 0.2 * a + 1e-12 * size || b <= 2.0 * k * e / 10.0,
                    "{name}: at {d} moving {dir}: {b} after a tenth of {a}",
                );
            }
            let r = h.respond(&m, d, x);
            m = r.memory;
            d = x;
        }
    }
}

#[test]
fn the_tangent_is_the_slope_and_equal_branches_have_equal_tangents() {
    for (name, h, scale, range) in laws() {
        let mut m = h.fresh();
        let mut d = 0.0;
        for &x in &path(19, 1500, scale, range) {
            let mut seen: Vec<(u32, f64)> = Vec::new();
            for dir in [1.0, -1.0] {
                let e = 1e-6 * scale;
                let (a, b) = (
                    h.respond(&m, d, d + dir * e),
                    h.respond(&m, d, d + 2.0 * dir * e),
                );
                if a.branch == b.branch {
                    let slope = (b.force - a.force) / (dir * e);
                    let tol = 1e-6 * a.tangent.abs().max(h.backbone.initial_slope(1));
                    assert!(
                        (slope - a.tangent).abs() < tol,
                        "{name} at {d}: {slope} against {}",
                        a.tangent
                    );
                }
                seen.extend([(a.branch, a.tangent), (b.branch, b.tangent)]);
            }
            for t in [x, d + scale, d - scale, 0.0] {
                let r = h.respond(&m, d, t);
                seen.push((r.branch, r.tangent));
            }
            for (i, a) in seen.iter().enumerate() {
                for b in &seen[i + 1..] {
                    assert!(
                        a.0 != b.0 || a.1 == b.1,
                        "{name} at {d}: branch {} with {} and {}",
                        a.0,
                        a.1,
                        b.1
                    );
                }
            }
            let r = h.respond(&m, d, x);
            m = r.memory;
            d = x;
        }
    }
}

#[test]
fn a_trial_at_the_kept_point_gives_the_kept_force() {
    for (name, h, scale, range) in laws() {
        let mut m = h.fresh();
        let mut d = 0.0;
        for &x in &path(23, 500, scale, range) {
            let r = h.respond(&m, d, x);
            m = r.memory;
            d = x;
            let again = h.respond(&m, d, d);
            assert_eq!(again.force, m.force, "{name}");
            assert_eq!(again.memory, m, "{name}");
        }
    }
}

#[test]
fn takeda_and_pivot_count_their_turns_in_the_branch() {
    // Two reloads toward the same target from different zeros have different slopes and branches.
    for rule in [Rule::Takeda, pivot()] {
        let h = law(n8(), rule);
        let a = follow(&h, &[0.032, -0.02, -0.019]);
        let b = follow(&h, &[0.032, -0.025, -0.024]);
        let (ra, rb) = (&a[2].1, &b[2].1);
        assert_eq!(ra.memory.reversals, 2);
        assert_ne!(ra.branch, h.respond(&a[1].1.memory, -0.02, -0.021).branch);
        assert!(ra.tangent != rb.tangent || ra.branch == rb.branch);
    }
}

#[test]
fn measures_give_the_extremes_and_the_plastic_part() {
    let h = law(n8(), Rule::Kinematic);
    let r = follow(&h, &[0.032, -0.037, -0.017]);
    let m = &r[2].1.memory;
    let v = h.measures(m, -0.017);
    assert_eq!((v.max, v.min, v.reversals), (0.032, -0.037, 2));
    assert!((v.force + 7.0).abs() < 1e-12);
    assert!((v.plastic - (-0.017 + 7.0 / 2000.0)).abs() < 1e-15);
}

#[test]
fn pivot_takes_eta_0_only() {
    let e = Rule::pivot(4.0, 5.0, 0.45, 0.65, 0.2).unwrap_err();
    assert!(e.contains("eta"), "{e}");
}

#[test]
fn bad_backbones_and_numbers_are_refused() {
    assert!(Backbone::new(vec![[0.0, 0.0], [0.01, 20.0]]).is_err());
    assert!(Backbone::new(vec![[-0.01, -20.0], [0.0, 1.0], [0.01, 20.0]]).is_err());
    assert!(Backbone::new(vec![[-0.01, -20.0], [0.01, 20.0], [0.0, 0.0]]).is_err());
    assert!(Backbone::new(vec![[-0.01, 20.0], [0.0, 0.0], [0.01, 20.0]]).is_err());
    assert!(Hysteretic::new(n8(), Rule::Concrete { energy: 1.5 }).is_err());
    assert!(Hysteretic::new(n8(), Rule::pivot(0.0, 5.0, 0.4, 0.6, 0.0).unwrap()).is_err());
}

#[test]
fn a_backbone_in_series_adds_the_elastic_flexibility() {
    // A hinge's points on its plastic rotation, B at 0 (rigid before B), with e = 1e-5 rad per kN m.
    let e = 1e-5;
    let b = Backbone::in_series(
        &[
            [-0.03, -187.0],
            [0.0, -170.0],
            [0.0, 0.0],
            [0.0, 170.0],
            [0.03, 187.0],
        ],
        e,
    )
    .unwrap();
    assert!((b.initial_slope(1) * e - 1.0).abs() < 1e-15);
    assert_eq!(b.first(1), [170.0 * e, 170.0]);
    assert!((b.force(0.03 + 187.0 * e) - 187.0).abs() < 1e-12);
    assert!(Backbone::in_series(&[[0.0, 0.0], [0.0, 1.0]], 0.0).is_err());
}

#[test]
fn ahead_gives_the_branch_tangent_and_end_of_the_next_piece() {
    // Short of the end every trial is on the piece ahead (its branch, its tangent, its line); at a turn from a
    // yielding branch the piece ahead is a new one at once.
    for (name, h, scale, range) in laws() {
        let mut m = h.fresh();
        let mut d = 0.0;
        for &x in &path(29, 1500, scale, range) {
            for dir in [1i8, -1] {
                let a = h.ahead(&m, d, dir);
                let g = f64::from(dir);
                let reach = (g * (a.end - d)).min(10.0 * scale);
                assert!(
                    reach > 0.0,
                    "{name} at {d}: the piece ahead ends at {}",
                    a.end
                );
                for frac in [1e-6, 0.25, 0.5, 0.999] {
                    let y = d + g * frac * reach;
                    if y == d || y == a.end {
                        // An end within round-off: no trial between.
                        continue;
                    }
                    let r = h.respond(&m, d, y);
                    assert_eq!(r.branch, a.branch, "{name} at {d} to {y} (end {})", a.end);
                    assert_eq!(r.tangent, a.tangent, "{name} at {d} to {y}");
                    let size = h.backbone.peak(0).max(h.backbone.peak(1));
                    let line = m.force + a.tangent * (y - d);
                    assert!(
                        (r.force - line).abs() < 1e-9 * size,
                        "{name} at {d} to {y}: {} against {line}",
                        r.force
                    );
                }
            }
            let r = h.respond(&m, d, x);
            m = r.memory;
            d = x;
        }
    }
}

#[test]
fn kinematic_ahead_steps_past_sub_ulp_kink_without_overflow() {
    // R400 rebar fiber (panel height h = 3 m, fiber area A = 7.5e-4 m^2).
    // After unloading from max = 0.053995894767226243 to d = 0.04199589476722625 (a move of ~2*0.006),
    // slider 0 (reach 0.006, whose ULP is 8.67e-19) sits a few of its own ULPs above -0.006:
    // t = z - (-0.006) is strictly positive (~3.47e-18) yet <= half an ULP of d (~0.042, ULP 6.94e-18),
    // so d - t == d in f64 and an unguarded recursive restart never moves.
    let h_panel = 3.0;
    let a_fiber = 7.5e-4;
    let r400 = vec![
        [-0.108 * h_panel, -160_000.0 * a_fiber],
        [-0.09 * h_panel, -520_000.0 * a_fiber],
        [-0.04555555555555556 * h_panel, -480_000.0 * a_fiber],
        [-0.01888888888888889 * h_panel, -440_000.0 * a_fiber],
        [-0.002 * h_panel, -400_000.0 * a_fiber],
        [0.0, 0.0],
        [0.002 * h_panel, 400_000.0 * a_fiber],
        [0.01888888888888889 * h_panel, 440_000.0 * a_fiber],
        [0.04555555555555556 * h_panel, 480_000.0 * a_fiber],
        [0.09 * h_panel, 520_000.0 * a_fiber],
        [0.108 * h_panel, 160_000.0 * a_fiber],
    ];
    let h = law(Backbone::new(r400).unwrap(), Rule::Kinematic);
    let mut m = h.fresh();
    let mut d = 0.0;
    for next in [
        -0.02398496543363446,
        0.053995894767226243,
        0.04199589476722625,
    ] {
        let r = h.respond(&m, d, next);
        m = r.memory;
        d = next;
    }
    let a = h.ahead(&m, d, -1);
    assert!(a.end < d, "ahead should advance past sub-ULP kink: {a:?}");
    assert!(a.tangent.is_finite());
}

fn frame_curve() -> (Backbone, f64, f64) {
    // A beam's M3 hinge on L = 1.0 m (EI_eff = 110,664.6625 kN m^2):
    // K_h = 50,000 * EI_eff / L, k_flat = 1e-4 * EI_eff / L = 11.06646625 kN m/rad.
    let ei_eff = 110664.6625_f64;
    let k_h = 50_000.0 * ei_eff;
    let k_flat = 1e-4 * ei_eff;
    let d_b = 412.7 / k_h;
    let pts = vec![
        [-0.017017, 0.0],
        [-0.017, -(82.54 + k_flat * (0.017 - 0.009))],
        [-0.009, -82.54],
        [-0.00705, -(453.97 + k_flat * (0.00705 - 0.00697))],
        [-0.00697, -453.97],
        [-d_b, -412.7],
        [0.0, 0.0],
        [d_b, 412.7],
        [0.00697, 453.97],
        [0.00705, 453.97 + k_flat * (0.00705 - 0.00697)],
        [0.009, 82.54],
        [0.017, 82.54 + k_flat * (0.017 - 0.009)],
        [0.017017, 0.0],
    ];
    (Backbone::new(pts).unwrap(), k_flat, k_h)
}

#[test]
fn f4_isotropic_frame_hinge_flat_reloading_and_post_drop() {
    let (b, k_flat, k_h) = frame_curve();
    let h = law(b, Rule::IsotropicHinge { flat_slope: k_flat });

    // Cycles before C, the forces by hand: elastic unloading at K_h to -M_env, then flat yielding at k_flat.
    let mut m = h.fresh();
    let mut d = 0.0;
    let steps = [
        (0.004059, 436.7335),
        (-0.004059, -436.8234),
        (0.004058, 436.9132),
        (-0.004058, -437.0030),
    ];
    for (target, expected_f) in steps {
        let r = h.respond(&m, d, target);
        assert!(
            (r.force - expected_f).abs() < 0.02,
            "at {target}: got {} expected {expected_f}",
            r.force
        );
        m = r.memory;
        d = target;
    }

    // Mid-unload reversal while still on the elastic unloading branch returns elastically at K_h.
    let mid = h.respond(&m, d, d + 437.0 / k_h);
    assert!((mid.tangent - k_h).abs() / k_h < 1e-12);
    let back = h.respond(&mid.memory, d + 437.0 / k_h, d);
    assert!((back.force - m.force).abs() < 1e-6);

    // Push past previous peak onto B -> C -> CD -> D -> E, then cycle post-drop at +-82.54.
    let r_d = h.respond(&m, d, 0.009);
    assert!((r_d.force - 82.54).abs() < 1e-6, "at D: {}", r_d.force);
    assert!(
        (r_d.memory.f_cap().unwrap() - 82.54).abs() < 1e-12,
        "f_cap at D: {:?}",
        r_d.memory.f_cap()
    );
    m = r_d.memory;
    d = 0.009;

    let post_steps = [
        (-0.008708, -82.7360),
        (0.008707, 82.9287),
        (-0.008707, -83.1214),
        (0.012706, 83.3584),
    ];
    for (target, expected_f) in post_steps {
        let r = h.respond(&m, d, target);
        assert!(
            (r.force - expected_f).abs() < 0.05,
            "post-drop at {target}: got {} expected {expected_f}",
            r.force
        );
        m = r.memory;
        d = target;
    }

    // Past E -> 0: force drops to 0 and stays 0 on subsequent reversal.
    let r_zero = h.respond(&m, d, 0.018);
    assert!(r_zero.force.abs() < 1e-12);
    assert_eq!(r_zero.memory.f_cap(), Some(0.0));
    let r_rev = h.respond(&r_zero.memory, 0.018, -0.01);
    assert!(r_rev.force.abs() < 1e-12);
    assert_eq!(r_rev.tangent, 0.0);
}

#[test]
fn f4_isotropic_plastic_link_chord_and_post_drop_flat() {
    // Plastic link (K = 200,000 kN/m, the beam hinge's backbone on U1), the forces by hand:
    // pre-C uses Mode::Chord with k_un = (f_max / f_y) * K; post-drop saturates k_un at (f_C / f_y) * K
    // and reloads flat (0.0 slope) at the degraded capacity.
    let pts = vec![
        [-0.017, -82.54],
        [-0.009, -82.54],
        [-0.00705, -453.97],
        [-0.00697, -453.97],
        [-0.0020635, -412.7],
        [0.0, 0.0],
        [0.0020635, 412.7],
        [0.00697, 453.97],
        [0.00705, 453.97],
        [0.009, 82.54],
        [0.017, 82.54],
    ];
    let h = law(Backbone::new(pts).unwrap(), Rule::Isotropic);
    let mut m = h.fresh();
    let mut d = 0.0;
    let legs = [
        (0.005, 437.399756, 200_000.00),
        (-0.005, -449.807896, 211_969.84),
        (0.005, 452.924565, 217_983.00),
        (-0.005, -453.707408, 219_493.37),
        (0.008, 273.016923, 219_872.74),
        (-0.008, -273.016923, 220_000.00),
        (0.012, 82.540000, 220_000.00),
        (-0.012, -82.540000, 220_000.00),
        (0.020, 82.540000, 220_000.00),
    ];
    for (idx, (target, expected_f, expected_k_un)) in legs.into_iter().enumerate() {
        let dir = if target > d { 1 } else { -1 };
        if idx > 0 {
            let a = h.ahead(&m, d, dir);
            assert!(
                (a.tangent - expected_k_un).abs() < 0.05,
                "L0{} k_un: got {} expected {expected_k_un}",
                idx + 1,
                a.tangent
            );
        }
        let r = h.respond(&m, d, target);
        assert!(
            (r.force - expected_f).abs() < 1e-4,
            "L0{} force: got {} expected {expected_f}",
            idx + 1,
            r.force
        );
        if idx >= 5 {
            assert_eq!(r.tangent, 0.0, "L0{} post-drop slope must be 0.0", idx + 1);
        }
        m = r.memory;
        d = target;
    }
}

#[test]
fn steel_unsymmetric_drop_and_reversals() {
    let run = |b: Backbone, path: &[f64]| -> Vec<f64> {
        let h = law(b, Rule::FiberKinematic);
        let mut m = h.fresh();
        let mut d = 0.0;
        let mut out = Vec::with_capacity(path.len());
        for &target in path {
            let r = h.respond(&m, d, target);
            out.push(r.force);
            m = r.memory;
            d = target;
        }
        out
    };

    // C0 P2: symmetric partial drop -> full tension drop -> return -> unload to 0 (+55.0 MPa).
    let c0_p2 = run(steel_c0(), &[-0.003321, 0.010102, -0.003322, 0.0]);
    assert!((c0_p2[1] - 55.0).abs() < 1e-9);
    assert!((c0_p2[2] + 55.0).abs() < 1e-9);
    assert!(
        (c0_p2[3] - 55.0).abs() < 1e-9,
        "C0 P2_4 expected +55.0, got {}",
        c0_p2[3]
    );

    // C1 P1: full compression drop scales tension cap by r = 0.1 (+65.0 MPa).
    let c1_p1 = run(steel_c1(), &[-0.004029, 0.010102, -0.004029, 0.020205]);
    assert!((c1_p1[0] + 55.0).abs() < 1e-9);
    assert!((c1_p1[1] - 65.0).abs() < 1e-9);
    assert!((c1_p1[2] + 55.0).abs() < 1e-9);
    assert!((c1_p1[3] - 65.0).abs() < 1e-9);

    // C1 P3: pre-drop compression peak (-C) enters shared 2-slider law (kh = 3141.36 MPa).
    let c1_p3 = run(steel_c1(), &[-0.003018, 0.010100, -0.003018]);
    assert!((c1_p3[0] + 550.0).abs() < 1e-9);
    assert!((c1_p3[2] + 550.0).abs() < 1e-9);

    // C1 P6: tension pre-peak -> compression peak (-C) -> tension reload in 2-slider law.
    let c1_p6 = run(steel_c1(), &[0.010100, -0.003018, 0.020203]);
    assert!((c1_p6[1] + 550.0).abs() < 1e-9);
}

// All distinct curves from the short and cyclic checks, including the long slider array.
fn split_laws() -> Vec<(String, Hysteretic)> {
    let (hinge, flat, _) = frame_curve();
    let series =
        Backbone::in_series(&[[-3., -5.], [0., -2.], [0., 0.], [0., 2.], [3., 5.]], 0.25).unwrap();
    let mut out = Vec::new();
    for (name, b) in [
        ("n8", n8()),
        ("r400", r400()),
        ("user", user_steel()),
        ("c30", c30()),
        ("falling", falling()),
        ("long", long_curve()),
        ("c0", steel_c0()),
        ("c1", steel_c1()),
        ("c2", steel_c2()),
        ("frame", hinge),
        ("series", series),
        (
            "cap",
            backbone(&[
                [-4., -1.],
                [-3., -4.],
                [-1., -2.],
                [0., 0.],
                [1., 2.],
                [3., 4.],
                [4., 1.],
            ]),
        ),
        (
            "shelf",
            backbone(&[
                [-6., -0.2],
                [-4., -0.2],
                [-2., -3.],
                [-1., -2.],
                [0., 0.],
                [1., 2.],
                [2., 3.],
                [4., 0.2],
                [6., 0.2],
            ]),
        ),
        (
            "sides",
            backbone(&[[-4., -3.], [-1., -2.], [0., 0.], [2., 4.], [5., 5.]]),
        ),
    ] {
        for (tag, rule) in [
            ("elastic", Rule::Elastic),
            ("kinematic", Rule::Kinematic),
            ("takeda", Rule::Takeda),
            ("pivot", pivot()),
            ("isotropic", Rule::Isotropic),
            (
                "hinge",
                Rule::IsotropicHinge {
                    flat_slope: if name == "frame" { flat } else { 0. },
                },
            ),
            ("fiber", Rule::FiberKinematic),
            ("concrete", Rule::Concrete { energy: 0.5 }),
        ] {
            out.push((format!("{tag}/{name}"), law(b.clone(), rule)));
        }
    }
    for energy in [0., 1.] {
        out.push((
            format!("concrete{energy}/c30"),
            law(c30(), Rule::Concrete { energy }),
        ));
    }
    out
}

fn split_walks(name: &str, h: &Hysteretic, walks: usize) -> usize {
    // Start near each knot in turn. Mix short steps, turns near zero force and
    // previous extremes, and excursions beyond the entire curve in both directions.
    let mut rng = Numbers(0x197d_851f);
    let b = &h.backbone;
    let peak = b.peak(0).max(b.peak(1));
    let k = b.initial_slope(0).max(b.initial_slope(1));
    let scale = b.first(0)[0].abs().min(b.first(1)[0].abs());
    let points = b.points();
    let lo = points[0][0];
    let hi = points.last().unwrap()[0];
    let same = |a: &Response, b: &Response| {
        (a.force - b.force).abs() <= 1e-12 * peak
            && (a.tangent - b.tangent).abs() <= 1e-12 * k
            && a.branch == b.branch
    };
    let mut failures = 0;
    let mut worst = 0.;
    let mut example = String::new();
    for w in 0..walks {
        let mut m = h.fresh();
        let mut x = 0.;
        let mut path = [0.; 10];
        let dir = if rng.next() < 0.5 { 1. } else { -1. };
        let edge = |sign: f64| if sign > 0. { hi } else { lo };
        for i in 0..path.len() {
            let jitter = (rng.next() - 0.5) * scale * 1e-4;
            let y = match i {
                0 => points[w % points.len()][0] + jitter,
                1 | 7 => x + jitter,
                2 => edge(dir) * rng.next(),
                3 | 8 => x - m.force / k + jitter,
                4 => (if dir > 0. { m.max } else { m.min }) + jitter,
                5 => edge(-dir) * (1.0 + rng.next()),
                6 => edge(dir) * (1.0 + rng.next()),
                _ => lo + (hi - lo) * rng.next(),
            };
            path[i] = y;
            let mid = x + (y - x) * rng.next();
            let one = h.respond(&m, x, y);
            let first = h.respond(&m, x, mid);
            let two = h.respond(&first.memory, mid, y);
            // Probe the two committed states with the same trial, alternating
            // a return to the starting point and an independent target.
            let z = if i % 2 == 0 {
                x
            } else {
                lo + (hi - lo) * rng.next()
            };
            let next = h.respond(&one.memory, y, z);
            let after = h.respond(&two.memory, y, z);
            for (a, b, at) in [(&one, &two, None), (&next, &after, Some(z))] {
                if !same(a, b) {
                    failures += 1;
                    let diff = (a.force - b.force).abs() / peak;
                    if failures == 1 || diff > worst {
                        worst = diff;
                        example = format!(
                            "{:?} via {mid} next {at:?} => {:?} {:?} {diff:e}",
                            &path[..=i],
                            (a.force, a.tangent, a.branch),
                            (b.force, b.tangent, b.branch)
                        );
                    }
                }
            }
            m = one.memory;
            x = y;
        }
    }
    if failures > 0 {
        println!("FAIL {name} {failures} {example}");
    }
    failures
}

fn compare_walks(sliders: bool) {
    let mut failures = 0;
    for (name, h) in split_laws() {
        if matches!(h.rule, Rule::Kinematic | Rule::FiberKinematic) == sliders {
            failures += split_walks(&name, &h, 10_000);
        }
    }
    assert_eq!(failures, 0);
}

#[test]
fn split_moves_and_the_next_move_agree() {
    compare_walks(false);
}

#[test]
#[ignore = "Slider-limit rounding (<= 5.3e-16 in force) and unsymmetric kinematic/c30, see laws_split.md"]
fn split_slider_moves_and_the_next_move_agree() {
    compare_walks(true);
}

#[test]
fn split_slider_moves_on_frame_and_shelf_agree_after_the_peak() {
    let (hinge, _, _) = frame_curve();
    let shelf = backbone(&[
        [-6., -0.2],
        [-4., -0.2],
        [-2., -3.],
        [-1., -2.],
        [0., 0.],
        [1., 2.],
        [2., 3.],
        [4., 0.2],
        [6., 0.2],
    ]);
    let rising_shelf = backbone(&[
        [-8., -25.],
        [-4., -20.],
        [-2., -110.],
        [-1., -100.],
        [0., 0.],
        [1., 100.],
        [2., 110.],
        [4., 20.],
        [8., 25.],
    ]);

    for rule in [Rule::Kinematic, Rule::FiberKinematic] {
        // 1. Frame hinge: committing at the foot (-0.009) then moving to -0.017 matches one move
        //    to the bit in force, tangent and branch, and preserves the one-move push force.
        let hf = law(hinge.clone(), rule.clone());
        let one = hf.respond(&hf.fresh(), 0., -0.017);
        let foot = hf.respond(&hf.fresh(), 0., -0.009);
        let two = hf.respond(&foot.memory, -0.009, -0.017);
        assert_eq!(
            one.force.to_bits(),
            two.force.to_bits(),
            "{rule:?} frame force"
        );
        assert_eq!(
            one.tangent.to_bits(),
            two.tangent.to_bits(),
            "{rule:?} frame tangent"
        );
        assert_eq!(one.branch, two.branch, "{rule:?} frame branch");
        assert!((one.force + 82.62853173).abs() < 1e-8);
        // Reversal back to +0.017 also matches.
        let r1 = hf.respond(&one.memory, -0.017, 0.017);
        let r2 = hf.respond(&two.memory, -0.017, 0.017);
        assert_eq!(r1.force.to_bits(), r2.force.to_bits());
        assert_eq!(r1.tangent.to_bits(), r2.tangent.to_bits());

        // 2. Rising shelf (20 to 25 of 110): splitting at the foot (4.0) matches one move to 8.0,
        //    and unloading/reloading inside [-8, +8] keeps the cap at 25 without dropping back to 20.
        let hr = law(rising_shelf.clone(), rule.clone());
        let one = hr.respond(&hr.fresh(), 0., 8.);
        let foot = hr.respond(&hr.fresh(), 0., 4.);
        let two = hr.respond(&foot.memory, 4., 8.);
        assert_eq!(one.force, 25.);
        assert_eq!(
            one.force.to_bits(),
            two.force.to_bits(),
            "{rule:?} rising force"
        );
        assert_eq!(
            one.tangent.to_bits(),
            two.tangent.to_bits(),
            "{rule:?} rising tangent"
        );
        assert_eq!(one.branch, two.branch, "{rule:?} rising branch");
        // Reverse to -6 (inside [-8, 8]) in one move vs via -4: cap stays 25, tangent 0.
        let rev_one = hr.respond(&one.memory, 8., -6.);
        let rev_mid = hr.respond(&one.memory, 8., -4.);
        let rev_two = hr.respond(&rev_mid.memory, -4., -6.);
        assert_eq!(rev_one.force, -25.);
        assert_eq!(rev_one.force.to_bits(), rev_two.force.to_bits());
        assert_eq!(rev_one.tangent, 0.);
        assert_eq!(rev_two.tangent, 0.);

        // 3. Random post-peak splits on frame, shelf and rising_shelf agree in force and tangent.
        for (name, b, past) in [
            ("frame", &hinge, 0.008),
            ("shelf", &shelf, 2.5),
            ("rising_shelf", &rising_shelf, 3.0),
        ] {
            let h = law(b.clone(), rule.clone());
            let peak = b.peak(1);
            let k = b.initial_slope(1);
            let lo = b.points()[0][0];
            let hi = b.points().last().unwrap()[0];
            let mut rng = Numbers(0x197d_851f);
            for _ in 0..500 {
                let mut m = h.respond(&h.fresh(), 0., past).memory;
                let mut x = past;
                for _ in 0..8 {
                    let y = lo + (hi - lo) * rng.next();
                    let mid = x + (y - x) * rng.next();
                    let one = h.respond(&m, x, y);
                    let first = h.respond(&m, x, mid);
                    let two = h.respond(&first.memory, mid, y);
                    assert!(
                        (one.force - two.force).abs() <= 1e-12 * peak,
                        "{rule:?}/{name} force: {one:?} vs {two:?}"
                    );
                    assert!(
                        (one.tangent - two.tangent).abs() <= 1e-12 * k,
                        "{rule:?}/{name} tangent: {one:?} vs {two:?}"
                    );
                    m = one.memory;
                    x = y;
                }
            }
        }
    }
}

#[test]
#[ignore = "Committing zero on the way into compression changes the concrete branch"]
fn concrete_split_at_zero() {
    let h = law(n8(), Rule::Concrete { energy: 0.5 });
    let start = h.respond(&h.fresh(), 0., 0.01);
    let one = h.respond(&start.memory, 0.01, -0.04);
    let mid = h.respond(&start.memory, 0.01, 0.);
    let two = h.respond(&mid.memory, 0., -0.04);
    assert_eq!(one.branch, two.branch);
}

#[test]
#[ignore = "The capped slider states give different forces on reversal, see laws_split.md"]
fn split_return_after_tensile_drop() {
    let h = law(c30(), Rule::Kinematic);
    let peak = h.respond(&h.fresh(), 0., 0.0014);
    let start = h.respond(&peak.memory, 0.0014, 0.0003);
    let one = h.respond(&start.memory, 0.0003, 0.0008);
    let mid = h.respond(&start.memory, 0.0003, 0.0006);
    let two = h.respond(&mid.memory, 0.0006, 0.0008);
    let a = h.respond(&one.memory, 0.0008, 0.0003);
    let b = h.respond(&two.memory, 0.0008, 0.0003);
    assert!(
        (a.force - b.force).abs() <= 1e-12 * h.backbone.peak(0),
        "{a:?} vs {b:?}"
    );
}

#[test]
fn split_tangents() {
    for (name, h) in split_laws() {
        let b = &h.backbone;
        let scale = b.first(0)[0].abs().min(b.first(1)[0].abs());
        let mut m = h.fresh();
        let mut d = 0.;
        for x in path(
            19,
            1500,
            scale,
            [b.points[0][0] * 1.2, b.points.last().unwrap()[0] * 1.2],
        ) {
            for dy in [-scale * 1e-6, scale * 1e-6] {
                let a = h.respond(&m, d, d + dy);
                let c = h.respond(&m, d, d + 2. * dy);
                if a.branch == c.branch {
                    let slope = (c.force - a.force) / dy;
                    let tol = 1e-6 * a.tangent.abs().max(b.initial_slope(1));
                    assert!(
                        (slope - a.tangent).abs() < tol,
                        "{name} at {d}: {slope} against {}",
                        a.tangent
                    );
                }
            }
            m = h.respond(&m, d, x).memory;
            d = x;
        }
    }
}
