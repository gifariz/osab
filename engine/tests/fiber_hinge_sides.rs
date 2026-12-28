//! Fiber hinges whose section is not the same on both sides: which side of the frame a fiber stands on, and how linear
//! cases couple axial force and bending in them, by hand.

#![allow(clippy::needless_range_loop)]

use osab_solver::model::{Id, Model};
use osab_solver::results::{CaseResults, Step};
use osab_solver::Results;
use serde_json::{json, Value};

fn run(v: &Value) -> Results {
    osab_engine::run(&Model::from_json(&v.to_string()).unwrap()).unwrap()
}

/// A case's end: its last step when its steps are kept.
fn case<'a>(r: &'a Results, id: &str) -> &'a CaseResults {
    let c = r
        .cases
        .iter()
        .rfind(|c| c.id.0 == id && !matches!(c.step, Some(Step::Max | Step::Min)))
        .unwrap();
    assert_eq!(c.stopped, None, "{id}");
    c
}

fn near(got: f64, want: f64, within: f64, what: &str) {
    assert!((got - want).abs() <= within, "{what}: {got} against {want}");
}

/// A plumb column, 3 m high, with a fiber hinge at its base: local 2 along X, local 3 along Y. Steel that yields at
/// 250 MPa; 400 kN of axial force, then a push at the top to each side.
fn column(actions: Value, fibers: Value) -> Value {
    let push = |id: &str, dof: &str, force: &str, side: f64| {
        json!({"id": id, "loads": [{"pattern": force, "scale": side}], "nonlinear": {"continue_from": "GRAV",
            "control": {"type": "displacement", "joint": "T", "dof": dof, "target": 0.05 * side}}})
    };
    json!({
        "version": 5,
        "materials": [
            {"id": "E", "E": 2.0e8, "nu": 0.3, "weight": 0},
            {"id": "F", "E": 2.0e8, "nu": 0.3, "weight": 0, "nonlinear": {"hysteresis": "kinematic",
                "points": [[-0.1, -250100.0], [-0.00125, -250000.0], [0, 0], [0.00125, 250000.0], [0.1, 250100.0]]}}],
        "sections": [{"id": "S", "A": 0.02, "I22": 0.0004, "I33": 0.0004, "J": 0.0002, "As2": 0.01, "As3": 0.01}],
        "nodes": [{"id": "B"}, {"id": "T", "z": 3.0}],
        "supports": [{"node": "B", "fix": "fixed"}],
        "hinge_properties": [{"id": "Q", "type": "fiber-frame", "actions": actions, "length": 0.3,
            "section": {"fibers": fibers}}],
        "frames": [{"id": "C", "type": "frame", "nodes": ["B", "T"], "material": "E", "section": "S",
            "hinges": [{"property": "Q", "at": 0.0}]}],
        "load_patterns": [
            {"id": "P", "type": "other", "self_weight": 0, "node_loads": [{"node": "T", "fz": -400.0}]},
            {"id": "FX", "type": "other", "self_weight": 0, "node_loads": [{"node": "T", "fx": 1.0}]},
            {"id": "FY", "type": "other", "self_weight": 0, "node_loads": [{"node": "T", "fy": 1.0}]}],
        "load_cases": [
            {"id": "GRAV", "loads": [{"pattern": "P", "scale": 1.0}], "nonlinear": {}},
            push("X+", "UX", "FX", 1.0), push("X-", "UX", "FX", -1.0),
            push("Y+", "UY", "FY", 1.0), push("Y-", "UY", "FY", -1.0)]
    })
}

fn base(c: &CaseResults) -> [f64; 6] {
    let r = c.reactions.iter().find(|r| r.node.0 == "B").unwrap().values;
    [r.fx, r.fy, r.fz, r.mx, r.my, r.mz]
}

/// Two fibers 0.4 m apart, the strong one (1000 kN) on the + side and the weak one (250 kN) on the - side, under
/// 400 kN of compression. A push to the + side pulls the weak fiber to its yield: N = -250 - 400 on the strong one,
/// M = 0.2 (650 + 250) = 180. A push to the - side crushes the weak fiber: -150 on the strong one,
/// M = 0.2 (250 - 150) = 20. Along both local axes.
#[test]
fn the_stronger_side_is_where_the_fibers_stand() {
    for (axis, actions) in [("y", json!(["P", "M3"])), ("z", json!(["P", "M2"]))] {
        let fiber = |side: f64, area: f64| {
            let mut f = json!({"y": 0.0, "z": 0.0, "area": area, "material": "F"});
            f[axis] = json!(side);
            f
        };
        let r = run(&column(
            actions,
            json!([fiber(0.2, 0.004), fiber(-0.2, 0.001)]),
        ));
        let (cases, shear, moment) = if axis == "y" {
            (["X+", "X-"], 0, 4)
        } else {
            (["Y+", "Y-"], 1, 3)
        };
        for (id, want) in cases.into_iter().zip([180.0, 20.0]) {
            let c = case(&r, id);
            let at = base(c);
            near(
                at[shear].abs(),
                want / 3.0,
                0.002 * want,
                &format!("{id}: shear"),
            );
            // The hinge's own moment is the one the column stands on.
            let hinge = c.links.iter().find(|l| l.element.0 == "~hinge1").unwrap();
            let s = &hinge.stations[0];
            let own = if axis == "y" { -s.M3 } else { s.M2 };
            near(own, at[moment], 1e-6 * want, &format!("{id}: moment"));
            near(s.P, -400.0, 1e-3, &format!("{id}: axial force"));
        }
    }
}

const FIBERS: [[f64; 3]; 4] = [
    [-0.2, -0.1, 0.004],
    [-0.2, 0.1, 0.0012],
    [0.2, -0.1, 0.002],
    [0.2, 0.15, 0.003],
];
const TIP: [f64; 3] = [1.0, 0.7, 2.5];
const FORCES: [&str; 6] = ["fx", "fy", "fz", "mx", "my", "mz"];

/// A skewed, turned cantilever with unsymmetric fibers at both ends, one unit load case per direction of the tip,
/// nonlinear ("n fx", far below yield) and linear ("fx").
fn skewed() -> Value {
    let mut v = column(json!(["P", "M2", "M3"]), json!([]));
    v["hinge_properties"][0]["section"]["fibers"] = FIBERS
        .iter()
        .map(|[y, z, area]| json!({"y": y, "z": z, "area": area, "material": "F"}))
        .collect();
    v["sections"][0] = json!({"id": "S", "A": 0.01, "I22": 0.0001, "I33": 0.0004, "J": 0.0002, "As2": 0.005,
        "As3": 0.006});
    v["nodes"][1] = json!({"id": "T", "x": TIP[0], "y": TIP[1], "z": TIP[2]});
    v["frames"][0]["angle"] = json!(25);
    v["frames"][0]["hinges"] = json!([{"property": "Q", "at": 0.0}, {"property": "Q", "at": 1.0}]);
    let patterns = FORCES.map(|f| {
        json!({"id": f, "type": "other", "self_weight": 0, "node_loads": [{"node": "T", (f): 1.0}]})
    });
    let load = |f: &str| json!([{"pattern": f, "scale": 1.0}]);
    let linear = FORCES.map(|f| json!({"id": f, "loads": load(f)}));
    let nonlinear =
        FORCES.map(|f| json!({"id": format!("n {f}"), "loads": load(f), "nonlinear": {}}));
    v["load_patterns"] = json!(patterns);
    v["load_cases"] = json!([linear, nonlinear].concat());
    v
}

type Matrix = [[f64; 6]; 6];

/// The tip's flexibility by hand: the sections' flexibility over the free length and the two hinges', each carried to
/// the tip. Section forces P, V2, V3, T, M2, M3; the hinges' P, M2 and M3 are coupled by the fibers' first moments.
fn flexibility() -> Matrix {
    let length = TIP.iter().map(|x| x * x).sum::<f64>().sqrt();
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |a: [f64; 3]| {
        let n = a.iter().map(|x| x * x).sum::<f64>().sqrt();
        a.map(|x| x / n)
    };
    let one = unit(TIP);
    let level = unit(cross(one, [0.0, 0.0, 1.0]));
    let up = cross(level, one);
    let (s, c) = 25f64.to_radians().sin_cos();
    let two: [f64; 3] = std::array::from_fn(|i| c * up[i] + s * level[i]);
    let axes = [one, two, cross(one, two)];

    let mut local: Matrix = [[0.0; 6]; 6];
    // Section flexibility `f` at `d` before the tip.
    let mut add = |f: &Matrix, d: f64, weight: f64| {
        let mut at: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| f64::from(i == j)));
        at[4][2] = -d;
        at[5][1] = d;
        for i in 0..6 {
            for j in 0..6 {
                for a in 0..6 {
                    for b in 0..6 {
                        local[i][j] += weight * at[a][i] * f[a][b] * at[b][j];
                    }
                }
            }
        }
    };
    let (e, g, lp) = (2.0e8, 2.0e8 / 2.6, 0.3);
    let free = length - 2.0 * lp;
    // Shear has the whole length's flexibility on the free length; torsion keeps its own everywhere.
    let whole = length / free;
    let elastic = [
        1.0 / (e * 0.01),
        whole / (g * 0.005),
        whole / (g * 0.006),
        1.0 / (g * 0.0002),
        1.0 / (e * 0.0001),
        1.0 / (e * 0.0004),
    ];
    let elastic: Matrix =
        std::array::from_fn(|i| std::array::from_fn(|j| if i == j { elastic[i] } else { 0.0 }));
    for (d, weight) in [(lp, 1.0), (0.5 * length, 4.0), (length - lp, 1.0)] {
        add(&elastic, d, weight * free / 6.0);
    }
    let mut twist: Matrix = [[0.0; 6]; 6];
    twist[3][3] = 2.0 * lp * elastic[3][3];
    add(&twist, 0.0, 1.0);

    // The fibers on (stretch, turn about 2, turn about 3): 1, z, -y.
    let mut k = [[0.0; 3]; 3];
    for [y, z, area] in FIBERS {
        let v = [1.0, z, -y];
        for i in 0..3 {
            for j in 0..3 {
                k[i][j] += e * area / lp * v[i] * v[j];
            }
        }
    }
    let minor = |i: usize, j: usize| {
        let [a, b] = [(i + 1) % 3, (i + 2) % 3];
        let [c, d] = [(j + 1) % 3, (j + 2) % 3];
        k[a][c] * k[b][d] - k[a][d] * k[b][c]
    };
    let det: f64 = (0..3).map(|j| k[0][j] * minor(0, j)).sum();
    let mut hinge: Matrix = [[0.0; 6]; 6];
    for (i, a) in [0, 4, 5].into_iter().enumerate() {
        for (j, b) in [0, 4, 5].into_iter().enumerate() {
            hinge[a][b] = minor(j, i) / det;
        }
    }
    add(&hinge, length, 1.0);
    add(&hinge, 0.0, 1.0);

    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let mut sum = 0.0;
            for a in 0..3 {
                for b in 0..3 {
                    sum += axes[a][i % 3] * local[i / 3 * 3 + a][j / 3 * 3 + b] * axes[b][j % 3];
                }
            }
            sum
        })
    })
}

/// The tip's movements under the six unit loads of the cases named `prefix` + direction.
fn tip(r: &Results, prefix: &str) -> Matrix {
    FORCES.map(|f| {
        let c = case(r, &format!("{prefix}{f}"));
        let u = c.displacement(&Id("T".into())).unwrap();
        [u.ux, u.uy, u.uz, u.rx, u.ry, u.rz]
    })
}

fn same(got: &Matrix, want: &Matrix, within: f64, what: &str) {
    for i in 0..6 {
        for j in 0..6 {
            let size = (want[i][i] * want[j][j]).sqrt();
            near(
                got[i][j],
                want[i][j],
                within * size,
                &format!("{what}, {i} {j}"),
            );
        }
    }
}

/// Every movement of the tip under every unit load, far below yield, against the flexibility by hand.
#[test]
fn a_skewed_member_of_unsymmetric_fibers_bends_as_by_hand() {
    same(
        &tip(&run(&skewed()), "n "),
        &flexibility(),
        1e-5,
        "nonlinear",
    );
}

/// Linear cases couple axial force and both moments as the fibers do: against the flexibility by hand, and the same
/// movements and hinge forces as the first step of a nonlinear case.
#[test]
fn linear_cases_couple_axial_force_and_bending() {
    let r = run(&skewed());
    let (linear, nonlinear) = (tip(&r, ""), tip(&r, "n "));
    same(&linear, &flexibility(), 1e-5, "linear");
    same(&linear, &nonlinear, 1e-7, "linear and nonlinear");
    for f in FORCES {
        let (a, b) = (case(&r, f), case(&r, &format!("n {f}")));
        for (x, y) in a.links.iter().zip(&b.links) {
            assert_eq!(x.element, y.element);
            for (p, q) in x.end_forces.iter().zip(&y.end_forces) {
                near(*p, *q, 1e-5, &format!("{f}: forces of {}", x.element));
            }
        }
    }
}

/// The modes of a linear stiffness follow: the lowest period of a mass on a column whose fibers stand apart from its
/// axis, by hand from the flexibility along X (the mass moves only in X).
#[test]
fn modes_use_the_coupled_stiffness() {
    let mut v = skewed();
    v["masses"] = json!([{"node": "T", "ux": 20.0}]);
    v["mass_source"] = json!({"elements": false, "joint_masses": true, "lateral_only": false, "lump_at_stories": false});
    v["modal"] = json!({"id": "MODAL", "modes": 1});
    let r = run(&v);
    let want = 2.0 * std::f64::consts::PI * (20.0 * flexibility()[0][0]).sqrt();
    let got = r.modal.as_ref().unwrap().modes[0].period;
    near(got, want, 1e-5 * want, "period");
}

/// The same fibers on both sides couple nothing, exactly: such a hinge's linear stiffness stays that of its springs.
#[test]
fn a_symmetric_section_couples_nothing() {
    let mut v = skewed();
    v["materials"].as_array_mut().unwrap().push(json!({"id": "K", "E": 3.0e7, "nu": 0.2, "weight": 0,
        "nonlinear": {"hysteresis": "kinematic",
            "points": [[-0.02, -30000.0], [-0.001, -30000.0], [0, 0], [0.0001, 3000.0], [0.02, 3000.0]]}}));
    let coupled = |section: Value| {
        let mut v = v.clone();
        v["hinge_properties"][0]["section"] = section;
        let model = osab_mesh::mesh(&Model::from_json(&v.to_string()).unwrap())
            .unwrap()
            .model;
        let index = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (&n.id, i))
            .collect();
        let links = osab_solver::links::linear_links(&model, &index);
        assert_eq!(links.len(), 2);
        links[0].coupled
    };
    let whole = json!({"rectangle": {"b": 0.37, "h": 0.61, "concrete": "K", "steel": "F", "cover": 0.047,
        "bars": {"area": 0.00031, "count": [5, 4]}, "fibers": [7, 9]}});
    assert_eq!(coupled(whole), [0.0; 3]);
    assert!(coupled(v["hinge_properties"][0]["section"].clone())
        .iter()
        .all(|c| c.abs() > 1.0));
}
