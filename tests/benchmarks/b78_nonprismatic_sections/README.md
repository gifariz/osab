# B78 Nonprismatic frame sections
Cantilevers 4 m along X (fixed at x = 0) of nonprismatic sections made of rectangles 0.3 wide (R1 0.8, R2 0.4,
R3 0.16 deep): N1 R1 -> R2 with EI33 cubic and EI22 linear; N2 R1 -> R3 (depth 5 to 1); N4 a jump (R1 over an
absolute 2.0 m, then R2); N5 variable lengths 1 : 2 (R1 -> R2, then R2); N6 EI33 parabolic; N7 N1 with end
offsets 0.4 and 0.3 (flexible: the end sections inside them, the variation over the clear length); N13 N1 made
of end sections with I33 x 0.5 (their modifiers count). N3: a fixed-fixed beam 8 m, haunches R1 -> R2 over 1.5
m at both ends (EI33 cubic), R2 between. Cases: tip forces and moments in every direction, a uniform and a
point load, self weight; the modal case (half of each frame's mass at its tip: 21 periods). Hand: closed-form
flexibility integrals of the manual's variation ((EI)^(1/n) linear, A, shear areas and J linear), the
flexibility method for the fixed beam, reactions by statics (`checks/make_nonprismatic_benchmarks.py`).
Reference: the nonprismatic probe's sub-models (`checks/probe_data/nonprismatic`).

Reference files: `hand.json` (675 values).
