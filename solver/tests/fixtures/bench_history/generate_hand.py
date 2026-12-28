"""Generate the bench_history fixture (SDOF free decay + cyclic plastic link) and its
closed-form Newmark average-acceleration reference values."""

import json
import math
from pathlib import Path

HERE = Path(__file__).resolve().parent


def newmark_sdof_linear(m: float, k: float, c: float, dt: float, n_steps: int, ag_fn):
    """Average-acceleration (gamma=0.5, beta=0.25) integration of m u'' + c u' + k u = -m ag(t)."""
    u = 0.0
    v = 0.0
    a = (-m * ag_fn(0.0) - c * v - k * u) / m
    k_eff = k + (2.0 / dt) * c + (4.0 / (dt * dt)) * m
    rows = [(0.0, u, v, a)]
    for step in range(1, n_steps + 1):
        t = step * dt
        p = -m * ag_fn(t)
        rhs = p + m * ((4.0 / (dt * dt)) * u + (4.0 / dt) * v + a) + c * ((2.0 / dt) * u + v)
        u_next = rhs / k_eff
        a_next = (4.0 / (dt * dt)) * (u_next - u) - (4.0 / dt) * v - a
        v_next = v + 0.5 * dt * (a + a_next)
        u, v, a = u_next, v_next, a_next
        rows.append((t, u, v, a))
    return rows


def newmark_sdof_plastic_link(m: float, k_col: float, k_el: float, fy: float, k_post: float, dt: float, n_steps: int, ag_fn):
    """Average-acceleration integration with a parallel kinematic-hardening axial link."""
    # Kinematic return mapping matching OSAB's piecewise-linear kinematic link law:
    # elastic slope k_el, post-yield slope k_post, yield force fy.
    h_kin = k_el * k_post / (k_el - k_post)  # kinematic hardening modulus
    u = 0.0
    v = 0.0
    p_slip = 0.0
    a = (-m * ag_fn(0.0)) / m
    rows = [(0.0, u, v, a)]
    for step in range(1, n_steps + 1):
        t = step * dt
        p_ext = -m * ag_fn(t)
        u_pred = u + dt * v + 0.25 * dt * dt * a
        # Newton iteration on u_next
        u_try = u
        for _ in range(30):
            # Trial elastic force and shifted force
            f_tr = k_el * (u_try - p_slip)
            s = f_tr - h_kin * p_slip
            if abs(s) > fy:
                dp = math.copysign((abs(s) - fy) / (k_el + h_kin), s)
                p_new = p_slip + dp
                f_link = k_el * (u_try - p_new)
                k_link = k_post
            else:
                p_new = p_slip
                f_link = f_tr
                k_link = k_el
            a_try = (4.0 / (dt * dt)) * (u_try - u_pred)
            res = p_ext - m * a_try - k_col * u_try - f_link
            if abs(res) < 1e-13:
                break
            k_tan = (4.0 / (dt * dt)) * m + k_col + k_link
            u_try += res / k_tan
        a_next = (4.0 / (dt * dt)) * (u_try - u_pred)
        v_next = v + 0.5 * dt * (a + a_next)
        u, v, a, p_slip = u_try, v_next, a_next, p_new
        rows.append((t, u, v, a))
    return rows


def main():
    # Single-story guided column (L=4 m, 0.2x0.2 m, E=25e6 kN/m^2, nu=0.2)
    # plus a parallel horizontal kinematic plastic link on an independent copy.
    E = 25_000_000.0
    nu = 0.2
    G = E / (2.0 * (1.0 + nu))
    L = 4.0
    I = 0.2**4 / 12.0
    As = 5.0 / 6.0 * (0.2 * 0.2)
    k_col = 1.0 / (L**3 / (12.0 * E * I) + L / (G * As))
    m = 20.0
    omega = math.sqrt(k_col / m)

    # Pulse function: triangular-trapezoidal kick ending at 0.12 s, then zero to 2.0 s.
    kick_pts = [[0.0, 0.0], [0.02, 1.0], [0.08, 1.0], [0.12, 0.0], [2.0, 0.0]]

    def kick(t: float) -> float:
        for (t0, y0), (t1, y1) in zip(kick_pts, kick_pts[1:]):
            if t0 <= t <= t1:
                if t1 == t0:
                    return y1
                return y0 + (y1 - y0) * (t - t0) / (t1 - t0)
        return 0.0

    # Rayleigh two-period damping: T1=0.6 s, T2=1.8 s, z1=0.065, z2=0.055
    w1 = 2.0 * math.pi / 0.6
    w2 = 2.0 * math.pi / 1.8
    z1, z2 = 0.065, 0.055
    a0 = 2.0 * w1 * w2 * (z1 * w2 - z2 * w1) / (w2 * w2 - w1 * w1)
    a1 = 2.0 * (z2 * w2 - z1 * w1) / (w2 * w2 - w1 * w1)
    c_ray = a0 * m + a1 * k_col
    z_ray = c_ray / (2.0 * m * omega)

    # Modal 7% damping
    z_mod = 0.07
    c_mod = 2.0 * z_mod * m * omega

    dt = 0.01
    n_steps = 200
    ray_rows = newmark_sdof_linear(m, k_col, c_ray, dt, n_steps, lambda t: 1.2 * kick(t))
    mod_rows = newmark_sdof_linear(m, k_col, c_mod, dt, n_steps, lambda t: 1.2 * kick(t))

    # Cyclic sine motion for plastic link model (1.25 Hz, 0.5 s, scale 5 m/s^2)
    n_cyc = 50
    cyc_pts = [[i * dt, math.sin(2.0 * math.pi * 1.25 * i * dt)] for i in range(n_cyc + 1)]

    def cyc(t: float) -> float:
        return 5.0 * math.sin(2.0 * math.pi * 1.25 * t)

    k_el = 2000.0
    fy = 20.0
    k_post = 1000.0
    cyc_rows = newmark_sdof_plastic_link(m, k_col, k_el, fy, k_post, dt, n_cyc, cyc)

    # Model 1: free-decay bare column (decay_model.json)
    decay_model = {
        "version": 5,
        "title": "Bench history fixture: SDOF free decay",
        "dimension": "3D",
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "elastic", "E": E, "nu": nu, "weight": 0}],
        "sections": [
            {
                "id": "col",
                "A": 0.04,
                "I22": I,
                "I33": I,
                "J": 0.00022533333333333338,
                "depth": 0.2,
                "width": 0.2,
                "As2": As,
                "As3": As,
            }
        ],
        "nodes": [
            {"id": "base", "x": 0, "y": 0, "z": 0},
            {"id": "top", "x": 0, "y": 0, "z": L},
        ],
        "supports": [
            {"node": "base", "fix": "fixed"},
            {"node": "top", "fix": ["uy", "uz", "rx", "ry", "rz"]},
        ],
        "frames": [
            {"id": "c1", "type": "frame", "nodes": ["base", "top"], "material": "elastic", "section": "col"}
        ],
        "masses": [{"node": "top", "ux": m}],
        "mass_source": {"elements": False, "joint_masses": True, "lateral_only": True, "lump_at_stories": False},
        "modal": {"id": "modes", "modes": 1},
        "mesh": "off",
        "on_instability": "stop",
        "time_functions": [{"id": "kick", "points": kick_pts}],
        "history_cases": [
            {
                "id": "rayleigh",
                "type": "direct",
                "nonlinear": True,
                "loads": [{"dir": "X", "function": "kick", "scale": 1.2}],
                "steps": {"count": n_steps, "dt": dt},
                "integration": {"method": "newmark", "gamma": 0.5, "beta": 0.25},
                "substeps": {"max": dt, "min": 1e-8},
                "damping": {"rayleigh": {"periods": [0.6, 1.8], "ratios": [0.065, 0.055]}},
            },
            {
                "id": "modal_damping",
                "type": "direct",
                "nonlinear": True,
                "loads": [{"dir": "X", "function": "kick", "scale": 1.2}],
                "steps": {"count": n_steps, "dt": dt},
                "integration": {"method": "newmark", "gamma": 0.5, "beta": 0.25},
                "substeps": {"max": dt, "min": 1e-8},
                "modal": "modes",
                "damping": {"modal": {"ratio": z_mod}},
            },
        ],
    }

    # Model 2: cyclic plastic link (plastic_link.json)
    plastic_model = {
        "version": 5,
        "title": "Bench history fixture: cyclic plastic link",
        "dimension": "3D",
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "elastic", "E": E, "nu": nu, "weight": 0}],
        "sections": decay_model["sections"],
        "nodes": [
            {"id": "base", "x": 0, "y": 0, "z": 0},
            {"id": "top", "x": 0, "y": 0, "z": L},
            {"id": "anc", "x": -1, "y": 0, "z": L},
        ],
        "supports": [
            {"node": "base", "fix": "fixed"},
            {"node": "anc", "fix": "fixed"},
            {"node": "top", "fix": ["uy", "uz", "rx", "ry", "rz"]},
        ],
        "frames": decay_model["frames"],
        "link_properties": [
            {
                "id": "p_kin",
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]],
                    }
                },
            }
        ],
        "links": [{"id": "link1", "type": "linear", "nodes": ["anc", "top"], "property": "p_kin"}],
        "masses": [{"node": "top", "ux": m}],
        "mass_source": {"elements": False, "joint_masses": True, "lateral_only": True, "lump_at_stories": False},
        "mesh": "off",
        "on_instability": "stop",
        "time_functions": [{"id": "cyc", "points": cyc_pts}],
        "history_cases": [
            {
                "id": "cyclic",
                "type": "direct",
                "nonlinear": True,
                "loads": [{"dir": "X", "function": "cyc", "scale": 5.0}],
                "steps": {"count": n_cyc, "dt": dt},
                "integration": {"method": "newmark", "gamma": 0.5, "beta": 0.25},
                "substeps": {"max": dt, "min": 1e-8},
            }
        ],
    }

    (HERE / "model.json").write_text(json.dumps(decay_model, indent=2) + "\n")
    (HERE / "plastic_link.json").write_text(json.dumps(plastic_model, indent=2) + "\n")

    values = []
    # Sample times for decay cases (both during pulse and in free decay)
    for case_id, rows in [("rayleigh", ray_rows), ("modal_damping", mod_rows)]:
        for idx in [0, 5, 10, 20, 50, 100, 200]:
            t, u, v, a = rows[idx]
            values.append({"fixture": "free_decay", "kind": "disp", "case": case_id, "node": "top", "dof": "ux", "time": round(t, 6), "value": u, "tolerance": {"relative": 1e-8, "absolute": 1e-11}})
            values.append({"fixture": "free_decay", "kind": "velocity", "case": case_id, "node": "top", "dof": "ux", "time": round(t, 6), "value": v, "tolerance": {"relative": 1e-8, "absolute": 1e-10}})
            values.append({"fixture": "free_decay", "kind": "acceleration", "case": case_id, "node": "top", "dof": "ux", "time": round(t, 6), "value": a, "tolerance": {"relative": 1e-8, "absolute": 1e-10}})

    values.append({"fixture": "free_decay", "kind": "free_decay_damping_ratio", "case": "rayleigh", "value": z_ray, "tolerance": {"relative": 1e-8, "absolute": 1e-11}})
    values.append({"fixture": "free_decay", "kind": "damping_coefficient", "case": "rayleigh", "value": c_ray, "tolerance": {"relative": 1e-8, "absolute": 1e-10}})
    values.append({"fixture": "free_decay", "kind": "free_decay_damping_ratio", "case": "modal_damping", "value": z_mod, "tolerance": {"relative": 1e-8, "absolute": 1e-11}})
    values.append({"fixture": "free_decay", "kind": "damping_coefficient", "case": "modal_damping", "value": c_mod, "tolerance": {"relative": 1e-8, "absolute": 1e-10}})

    # Sample times for cyclic plastic link (fixture: plastic_link)
    for idx in [0, 5, 15, 25, 35, 50]:
        t, u, v, a = cyc_rows[idx]
        values.append({"fixture": "plastic_link", "kind": "link_deformation", "case": "cyclic", "element": "link1", "dof": "U1", "time": round(t, 6), "value": u, "tolerance": {"relative": 1e-7, "absolute": 1e-10}})
        values.append({"fixture": "plastic_link", "kind": "velocity", "case": "cyclic", "node": "top", "dof": "ux", "time": round(t, 6), "value": v, "tolerance": {"relative": 1e-7, "absolute": 1e-9}})
        values.append({"fixture": "plastic_link", "kind": "acceleration", "case": "cyclic", "node": "top", "dof": "ux", "time": round(t, 6), "value": a, "tolerance": {"relative": 1e-7, "absolute": 1e-9}})

    (HERE / "hand.json").write_text(
        json.dumps(
            {
                "source": "Closed-form Newmark average-acceleration integration (generate_hand.py)",
                "fixtures": {
                    "free_decay": "model.json",
                    "plastic_link": "plastic_link.json",
                },
                "values": values,
            },
            indent=2,
        )
        + "\n"
    )
    print(f"Wrote {len(values)} reference rows to {HERE / 'hand.json'}")


if __name__ == "__main__":
    main()
