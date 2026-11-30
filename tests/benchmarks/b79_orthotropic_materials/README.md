# B79 - Orthotropic materials

One orthotropic material W: e1 = 20e6, e2 = 5e6, e3 = 8e6, u12 = 0.15, u13 = 0.10, u23 = 0.12, g12 = 3e6, g13
= 4e6, g23 = 1.5e6 kN/m² (e1 / e2 = 4, so the two common Poisson conventions differ fourfold; g12 is neither
e1 / 2(1 + u12) nor e2 / 2(1 + u12)). The material axes are each area's local axes, which `areas[].angle`
turns. kN, m; written by `checks/make_orthotropic_benchmark.py`.

- **F**: a 3 m cantilever of W along X with a tip load in all six directions (TIP).
- **MP0, MP30, MP45, MP90**: a 2 x 1 m Membrane patch (t 0.1, one element), local axis 1 turned 0, 30, 45 and
  90 degrees from X, held statically determinate in its plane; uniform Nx = 20 kN/m (MEMX) and uniform shear
  Nxy = 10 kN/m (MEMS) by consistent joint loads.
- **PP0, PP30, PP45, PP90**: the same patch as a Shell-Thin plate (t 0.2): uniform Mx and My = 5 kN m/m (PLMX,
  PLMY) by joint moments on opposite edges, w held at three corners.
- **MM30, PM30**: MP30 and PP30 with section modifiers (f11 0.5, f22 0.8, f12 0.7; m11 0.5, m22 0.8, m12 0.7).
- **TS0, TS30, TS90, TM30**: Shell-Thick strips 2 x 0.5 m (t 0.4, four elements) fixed at one end, 10 kN down
  at the other (THKZ); TM30 with v13 0.5 and v23 0.8.
- **DR0, DR45**: a 1 x 1 m Membrane square, one corner free in X, Y and rotation about Z, a unit moment about
  Z there (DRZ): the drilling stiffness.
- **WJ0, WJ90**: a 3 x 3 m Shell-Thin wall of W (t 0.25, one element) in the X-Z plane, base fixed, with B25's
  isotropic beam from its top corner to a column 5 m away: 50 kN at the column top (WLAT), 20 kN/m down on the
  beam (WGRAV): the frame-to-wall joint spring.

Hand values (`hand.json`, closed forms): the cantilever with e1 and g12; the patches' constant states, which
one element reproduces exactly: strains (t Q)^-1 N and curvatures D^-1 M, Q the plane-stress matrix of the
compliance [1/e1, -u12/e2, 0; -u12/e2, 1/e2, 0; 0, 0, 1/g12] (the reference manual's Eqn. 6-5 with s33 = 0)
turned to the global axes, D = t^3/12 Q; the joint displacements by integrating the strains from the supports
(the drilling rotation half the shear strain), forces and moments in the local axes, and the reactions. The
modified patches: each term (i, j) of the local matrix times sqrt(a_i a_j). Every hand value equals the
reference program's to round-off (largest relative difference 1.3e-13), which settles the Poisson convention,
the material axes and the modifier rule.

| Rule | B79 against the reference | The alternative | |---|---|---| | Drilling penalty 0.4 g12 t | DR0, DR45
within 8.6e-12 of the tolerance | e1 / 2(1 + u12): 480 tolerances off (660 on the walls) | | Frame-to-wall
spring with e1 (e1 > e2 here) | WJ0, WJ90 within 5.6e-12 | e2: 1,900 to 3,000 off | | Thick-plate shear 5/6
g13, 5/6 g23 | TS0, TS30, TS90, TM30 within 4.1e-7 | factor 1: 10 to 110 off |

Reference files: `hand.json` (912 values).
